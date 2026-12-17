//! The tabs as a strip along the top of the window, with the button that
//! opens one more after them.
//!
//! It follows fndn's closable pill tabs. The active tab sits on a filled
//! pill that glides to the tab the user chooses; under the pointer a tab's
//! text darkens and its close button shows. A tab that opens makes its room
//! and one that closes gives it back. From the keyboard all of it is there
//! at once.
//!
//! The tabs share the room the strip is given: each is as wide as the
//! others, up to a width a title reads well in. When they are too many for
//! their titles they keep their icons only, and past that the strip scrolls.
//! It then keeps the active tab in sight: when another tab becomes active, or
//! the room changes, it scrolls by the least that shows that tab whole. In
//! between, the user scrolls it where they like.

use crate::{
    navigation::shortcut,
    shell::{Intent, IntentHandler},
    tab_face::{SITE_ICON, TOOL, TabFace, tool},
};
use browser_core::{Command, Keymap, TabId};
use fndn::{
    ActiveTheme as _, Icon, IconName, Tooltip,
    motion::{self, Present, Timing, faded, mix},
    tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, RenderOnce, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, point, prelude::FluentBuilder as _,
    px,
};

/// A tab's height, and the room it keeps at its start and, for its close
/// button, at its end.
const HEIGHT: f32 = 26.;
const INSET: f32 = 8.;
const CLOSE_ROOM: f32 = 24.;
/// The close button, and how far it is from the tab's end.
const CLOSE: f32 = 16.;
const CLOSE_INSET: f32 = 4.;
/// What separates two tabs, and the tabs from the button after them.
const GAP: f32 = 2.;
/// How wide a tab is when there is room, and how narrow it gets before the
/// strip scrolls.
const WIDEST: f32 = 220.;
const NARROWEST: f32 = 36.;
/// A tab narrower than this has no room for a title: it shows its icon.
const TITLED_FROM: f32 = 72.;

#[derive(IntoElement)]
pub struct TabStrip {
    tabs: Vec<TabFace>,
    /// The width the strip may take.
    room: Pixels,
    /// The user last pressed a key: what changes is there at once.
    instant: bool,
    new_tab: Option<SharedString>,
    on_intent: IntentHandler,
}

impl TabStrip {
    /// A strip of `tabs` that takes no more than `room`.
    pub fn new(
        tabs: Vec<TabFace>,
        room: Pixels,
        instant: bool,
        keymap: &Keymap,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            tabs,
            room,
            instant,
            new_tab: shortcut(keymap, Command::NewTab),
            on_intent,
        }
    }
}

/// What the strip keeps from one frame to the next.
#[derive(Default)]
struct Kept {
    /// The active tab, and the room the tabs had, when the strip was last
    /// drawn.
    active: Option<TabId>,
    room: f32,
    /// How far the tabs are scrolled.
    scroll: ScrollHandle,
    /// The strip is on its way to showing the active tab, or keeps it in
    /// sight while tabs open and close around it.
    revealing: bool,
}

/// How wide each tab is when `tabs` of them, counting one that is arriving
/// or leaving for the share of its room it takes, are given `room`.
fn tab_width(room: f32, tabs: f32) -> f32 {
    if tabs <= 0. {
        return WIDEST;
    }
    (room / tabs - GAP).clamp(NARROWEST, WIDEST)
}

/// How far a list of tabs with `room` for them, scrolled by `scrolled`, is to
/// be scrolled to show whole the tab that starts `left` from the first tab's
/// start and is `width` long. It moves by the least that does: a tab that
/// shows whole leaves the list where it is. A tab longer than the room shows
/// its start. The sidebar asks the same of its column of tabs.
pub fn scroll_showing(left: f32, width: f32, room: f32, scrolled: f32) -> f32 {
    scrolled.max(left + width - room).min(left)
}

impl RenderOnce for TabStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            tabs,
            room,
            instant,
            new_tab,
            on_intent,
        } = self;
        let active = tabs.iter().find(|tab| tab.active).map(|tab| tab.id);
        let tabs = motion::presence(
            "strip-tabs",
            tabs.into_iter().map(|tab| (tab.id, tab)).collect(),
            Timing::REVEAL.unless(instant),
            window,
            cx,
        );

        // The widths are worked out here, so that the pill knows where each
        // tab is without a frame to measure.
        let for_tabs = (f32::from(room) - TOOL - GAP).max(0.);
        let shares: f32 = tabs.iter().map(|tab| tab.presence).sum();
        let width = tab_width(for_tabs, shares);
        let settled = tabs.iter().all(|tab| tab.presence == 1.);
        let mut left = 0.;
        let mut pill = None;
        let mut placed = Vec::with_capacity(tabs.len());
        for tab in tabs {
            let slot = (width + GAP) * tab.presence;
            if tab.item.active && !tab.leaving {
                pill = Some((left, width * tab.presence));
            }
            left += slot;
            placed.push(tab);
        }
        let all_tabs = left;

        // The pill glides when the user goes to another tab. When the tabs
        // themselves move (one opens, one closes, the window is resized) it
        // stays on its tab.
        let kept = window.use_keyed_state("strip-kept", cx, |_, _| Kept::default());
        let (chosen, revealing, scroll) = {
            let kept = kept.read(cx);
            let another = kept.active != active;
            (
                another && kept.active.is_some(),
                kept.revealing || another || kept.room != for_tabs,
                kept.scroll.clone(),
            )
        };
        let glide = if chosen && settled {
            Timing::GLIDE.unless(instant)
        } else {
            Timing::NONE
        };

        // The strip scrolls to show the active tab when that tab or the room
        // changes, and not otherwise: the user may have scrolled away from
        // it. It travels as the pill does, so that the two read as one move,
        // and while tabs open or close it stays on the tab frame by frame.
        let scrolled = -f32::from(scroll.offset().x);
        let showing = match pill {
            Some((left, width)) if revealing => scroll_showing(left, width, for_tabs, scrolled),
            _ => scrolled,
        };
        let scrolled = motion::follow("strip-scroll", showing, glide, window, cx);
        scroll.set_offset(point(px(-scrolled), px(0.)));
        kept.update(cx, |kept, _| {
            kept.active = active;
            kept.room = for_tabs;
            kept.revealing = revealing && (scrolled != showing || !settled);
        });

        let pill = pill.map(|(left, width)| {
            (
                motion::follow("strip-pill-left", left, glide, window, cx),
                motion::follow("strip-pill-width", width, glide, window, cx),
            )
        });

        let list = div()
            .id("strip-tabs")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(HEIGHT))
            .w(px(all_tabs.min(for_tabs)))
            .overflow_x_scroll()
            .track_scroll(&scroll)
            .children(pill.map(|(left, width)| {
                div()
                    .absolute()
                    .top_0()
                    .left(px(left))
                    .w(px(width))
                    .h(px(HEIGHT))
                    .rounded(px(tokens::RADIUS_CHIP))
                    // The strip lies on the window's chrome, where a field's
                    // fill does not show: the pill takes the fill of the
                    // current item, as the sidebar's active tab does.
                    .bg(colors.hover_2)
            }))
            .children(
                placed
                    .into_iter()
                    .map(|tab| strip_tab(tab, width, instant, on_intent.clone(), window, cx)),
            );

        let open = {
            let on_intent = on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(Command::NewTab), window, cx)
            }
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .text_size(px(tokens::TEXT_SM))
            .child(list)
            .child(
                tool("strip-new-tab", IconName::Plus)
                    .tooltip("New tab", new_tab)
                    .on_click(open),
            )
    }
}

/// One tab of the strip, in the room its presence gives it.
fn strip_tab(
    tab: Present<TabFace>,
    width: f32,
    instant: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let Present {
        item: tab,
        presence,
        leaving,
    } = tab;
    let id = tab.id;
    let active = motion::follow(
        tab.key("strip-tab-active"),
        if tab.active { 1. } else { 0. },
        Timing::BASE.unless(instant),
        window,
        cx,
    );
    let (hovered, on_hover) = motion::hover(tab.key("strip-tab-hover"), window, cx);
    let titled = width >= TITLED_FROM;
    let resting = if tab.asleep {
        colors.ink_3
    } else {
        colors.ink_2
    };

    let (close_hovered, on_close_hover) = motion::hover(tab.key("strip-close-hover"), window, cx);
    let close = {
        let on_intent = on_intent.clone();
        div()
            .id(tab.key("strip-close"))
            .absolute()
            .top(px((HEIGHT - CLOSE) / 2.))
            .right(px(CLOSE_INSET))
            .flex()
            .items_center()
            .justify_center()
            .size(px(CLOSE))
            .rounded(px(4.))
            // Shown on the active tab and under the pointer.
            .opacity(hovered.max(active))
            .bg(faded(colors.hover, close_hovered))
            .on_hover(on_close_hover)
            .on_click(move |_, window, cx| {
                // The tab under the button would take the click as its own.
                cx.stop_propagation();
                on_intent(Intent::Close(id), window, cx);
            })
            .child(Icon::new(IconName::X).size(px(11.)).color(mix(
                colors.ink_3,
                colors.ink,
                close_hovered,
            )))
    };
    let icon = div()
        .flex_none()
        .size(px(SITE_ICON))
        .child(tab.icon(SITE_ICON, window, cx));
    let title = tab.title.clone();
    let hinted = tab.hinted;

    div()
        .id(tab.key("strip-tab"))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .w(px(width * presence))
        .h(px(HEIGHT))
        .mr(px(GAP * presence))
        .rounded(px(tokens::RADIUS_CHIP))
        .overflow_hidden()
        .opacity(presence)
        .font_weight(FontWeight::MEDIUM)
        // Hover is a colour, as on every single-choice strip.
        .text_color(mix(resting, colors.ink, active.max(hovered)))
        .cursor_pointer()
        .on_hover(on_hover)
        .map(|tab| {
            if titled {
                tab.pl(px(INSET))
                    .pr(px(CLOSE_ROOM))
                    .child(icon)
                    .child(div().flex_1().min_w_0().truncate().child(title.clone()))
            } else {
                tab.justify_center().child(icon)
            }
        })
        .when(titled && !leaving, |tab| tab.child(close))
        .when(!leaving, |tab| {
            let activate = {
                let on_intent = on_intent.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on_intent(Intent::Activate(id), window, cx)
                }
            };
            tab.when(hinted, |tab| {
                tab.tooltip(move |_, cx| Tooltip::build(title.clone(), None, cx))
            })
            .on_click(activate)
            .on_mouse_down(MouseButton::Middle, {
                let on_intent = on_intent.clone();
                move |_, window, cx| on_intent(Intent::Close(id), window, cx)
            })
            // The other button asks for the tab's menu, where the pointer is.
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                // The menu takes the keys: the press gives them to nothing
                // that lies under the tab.
                window.prevent_default();
                on_intent(Intent::OpenTabMenu(id, event.position), window, cx)
            })
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_share_the_room_between_a_widest_and_a_narrowest() {
        // A few tabs do not spread over the whole strip.
        assert_eq!(tab_width(1200., 3.), WIDEST);
        // Many share it, each with the gap after it.
        assert_eq!(tab_width(1020., 10.), 100.);
        // Too many keep the least a tab needs: the strip scrolls.
        assert_eq!(tab_width(1000., 100.), NARROWEST);
        assert_eq!(tab_width(1000., 0.), WIDEST);
    }

    #[test]
    fn a_tab_that_arrives_takes_its_share_of_the_room_as_it_comes() {
        // Ten tabs and a half of one: the others have already made room.
        let width = tab_width(1020., 10.5);
        assert!(width < 100. && width > 94.);
    }

    #[test]
    fn a_tab_that_shows_whole_leaves_the_strip_where_it_is() {
        // Tabs of 36 with their gap, in room for ten of them.
        assert_eq!(scroll_showing(0., 36., 380., 0.), 0.);
        assert_eq!(scroll_showing(342., 36., 380., 0.), 0.);
        // Wherever the user scrolled the strip to, up to its very edges.
        assert_eq!(scroll_showing(152., 36., 380., 100.), 100.);
        assert_eq!(scroll_showing(100., 36., 380., 100.), 100.);
        assert_eq!(scroll_showing(444., 36., 380., 100.), 100.);
    }

    #[test]
    fn a_tab_past_the_end_of_the_room_is_brought_to_its_end() {
        // The eleventh tab is out of sight.
        assert_eq!(scroll_showing(380., 36., 380., 0.), 36.);
        // One far away, as a tab gone to by its number can be.
        assert_eq!(scroll_showing(1140., 36., 380., 0.), 796.);
        // One cut off shows whole, by no more than what was hidden of it.
        assert_eq!(scroll_showing(360., 36., 380., 0.), 16.);
    }

    #[test]
    fn a_tab_before_the_start_of_the_room_is_brought_to_its_start() {
        assert_eq!(scroll_showing(76., 36., 380., 500.), 76.);
        assert_eq!(scroll_showing(0., 36., 380., 500.), 0.);
        // One cut off shows whole, by no more than what was hidden of it.
        assert_eq!(scroll_showing(76., 36., 380., 90.), 76.);
    }

    #[test]
    fn a_strip_with_room_for_its_tabs_is_not_scrolled() {
        // Five tabs at their widest: the third, and the last.
        assert_eq!(scroll_showing(444., 220., 1200., 0.), 0.);
        assert_eq!(scroll_showing(888., 220., 1200., 0.), 0.);
    }

    #[test]
    fn a_tab_that_arrives_is_followed_as_it_takes_its_room() {
        // The eleventh tab opens at the end: the strip ends where it does.
        let halfway = scroll_showing(380., 18., 380., 0.);
        assert_eq!(halfway, 18.);
        assert_eq!(scroll_showing(380., 36., 380., halfway), 36.);
    }

    #[test]
    fn a_tab_wider_than_the_room_shows_its_start() {
        assert_eq!(scroll_showing(76., 36., 20., 0.), 76.);
        assert_eq!(scroll_showing(76., 36., 0., 500.), 76.);
    }
}
