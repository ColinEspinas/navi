//! The tabs as a strip along the top of the window, with the button that
//! opens one more after them.
//!
//! It follows fndn's closable pill tabs. The tab in view sits on a filled
//! pill that glides to the tab the user chooses; under the pointer a tab's
//! text darkens and its close button shows. A tab that opens makes its room
//! and one that closes gives it back. From the keyboard all of it is there
//! at once.
//!
//! The tabs share the room the strip is given: each is as wide as the
//! others, up to a width a title reads well in. When they are too many for
//! their titles they keep their icons only, and past that the strip scrolls.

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
    ParentElement as _, Pixels, RenderOnce, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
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

/// How wide each tab is when `tabs` of them, counting one that is arriving
/// or leaving for the share of its room it takes, are given `room`.
fn tab_width(room: f32, tabs: f32) -> f32 {
    if tabs <= 0. {
        return WIDEST;
    }
    (room / tabs - GAP).clamp(NARROWEST, WIDEST)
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
        let in_view = tabs.iter().find(|tab| tab.active).map(|tab| tab.id);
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
        let last_in_view = window.use_keyed_state("strip-in-view", cx, |_, _| None::<TabId>);
        let chosen = last_in_view.read(cx).is_some() && *last_in_view.read(cx) != in_view;
        last_in_view.update(cx, |last, _| *last = in_view);
        let glide = if chosen && settled {
            Timing::GLIDE.unless(instant)
        } else {
            Timing::NONE
        };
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
            .children(pill.map(|(left, width)| {
                div()
                    .absolute()
                    .top_0()
                    .left(px(left))
                    .w(px(width))
                    .h(px(HEIGHT))
                    .rounded(px(tokens::RADIUS_CHIP))
                    .bg(colors.field)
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
            // Shown on the tab in view and under the pointer.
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
            tab.tooltip(move |_, cx| Tooltip::build(title.clone(), None, cx))
                .on_click(activate)
                .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                    on_intent(Intent::Close(id), window, cx)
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
}
