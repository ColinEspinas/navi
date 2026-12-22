//! The tabs as a strip along the top of the window, with the button that
//! opens one more after them.
//!
//! It follows fndn's closable pill tabs. The active tab sits on a filled
//! pill that glides to the tab the user chooses; under the pointer a tab's
//! text darkens and its close button shows. A tab that opens makes its room
//! and one that closes gives it back. From the keyboard all of it is there
//! at once.
//!
//! The pinned tabs come first. They are narrow and show their icons only,
//! with no close button: a pinned tab tells its title to the pointer that
//! rests on it, as every tab does.
//!
//! A tab is dragged to another place among those of its kind, as
//! [`tab_drag`](crate::tab_drag) has it: the others make room where it would
//! land.
//!
//! The tabs that are not pinned share the room the pinned ones leave: each
//! is as wide as the others, up to a width a title reads well in. When they
//! are too many for their titles they keep their icons only, and past that
//! the strip scrolls, with the pinned tabs.
//! It then keeps the active tab in sight: when another tab becomes active, the
//! active tab is moved, or the room changes, it scrolls by the least that
//! shows that tab whole. In between, the user scrolls it where they like,
//! and it scrolls under a tab that is carried near an end of it.
//!
//! The favorites come before every tab, the same in every space, a square
//! tile each: see [`favorites_grid`](crate::favorites_grid).
//!
//! The tabs are those of the space shown, there at once when another space
//! is: see [`space_bar`](crate::space_bar). The strip starts
//! with the mark of that space, which opens the menu of the spaces.

use crate::{
    context_menu, favorites_grid,
    link_drop::{self, LinksOver},
    navigation::shortcut,
    shell::{Intent, IntentHandler},
    space_bar::{self, Spaces},
    tab_drag::{self, Group, Landed, Row, Slots, TabDrag},
    tab_face::{SITE_ICON, SplitEnd, TOOL, TabFace, tool},
};
use browser_core::{Command, Keymap, TabId};
use fndn::{
    ActiveTheme as _, Elevated as _, Icon, IconName, Tooltip, elevation, focus,
    motion::{self, Present, Timing, faded, mix},
    tokens,
};
use gpui::{
    AnyElement, App, Axis, ClickEvent, Div, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Pixels, RenderOnce, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, point, prelude::FluentBuilder as _,
    px,
};
use std::rc::Rc;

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
/// How wide a pinned tab is: what its icon needs, as the narrowest of the
/// others.
const PINNED: f32 = NARROWEST;
// What shows a title, and a close button with it, is the width: a pinned
// tab is to have neither.
const _: () = assert!(PINNED < TITLED_FROM);

#[derive(IntoElement)]
pub struct TabStrip {
    tabs: Vec<TabFace>,
    /// The favorites, before the tabs of every space.
    favorites: Vec<TabFace>,
    /// Links dragged over the window, which land among the tabs.
    links_over: Option<LinksOver>,
    /// The spaces of the window: the tabs are those of the space shown.
    spaces: Option<Spaces>,
    /// The width the strip may take.
    room: Pixels,
    new_tab: Option<SharedString>,
    on_intent: IntentHandler,
}

impl TabStrip {
    /// A strip of `tabs` that takes no more than `room`.
    pub fn new(
        tabs: Vec<TabFace>,
        room: Pixels,
        keymap: &Keymap,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            tabs,
            favorites: Vec::new(),
            links_over: None,
            spaces: None,
            room,
            new_tab: shortcut(keymap, Command::NewTab),
            on_intent,
        }
    }

    /// The favorites, shown before the tabs: see [`crate::favorites_grid`].
    pub fn favorites(mut self, favorites: Vec<TabFace>) -> Self {
        self.favorites = favorites;
        self
    }

    pub fn links_over(mut self, links: Option<LinksOver>) -> Self {
        self.links_over = links;
        self
    }

    /// The spaces of the window: the tabs are those of the space shown.
    pub fn spaces(mut self, spaces: Spaces) -> Self {
        self.spaces = Some(spaces);
        self
    }
}

/// What the strip keeps from one frame to the next.
#[derive(Default)]
struct Kept {
    /// The active tab, the order of the tabs and the room they had, when
    /// the strip was last drawn.
    active: Option<TabId>,
    order: Vec<TabId>,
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

/// How wide each of the tabs that are not pinned is when the strip has
/// `room`, of which the `pinned` tabs take theirs first. Both counts are of
/// shares, as [`tab_width`] has them.
fn shared_width(room: f32, pinned: f32, others: f32) -> f32 {
    tab_width(room - pinned * (PINNED + GAP), others)
}

/// The position among all the tabs of its space that `tab`, let go at `to`
/// among the tabs the strip shows, moves to: before the tab it took the
/// place of, or after the last. `positions` are the tabs the strip shows,
/// each with its position among all.
fn among_all(positions: &[(TabId, usize)], tab: TabId, to: usize) -> usize {
    let from = positions
        .iter()
        .find(|(id, _)| *id == tab)
        .map_or(0, |(_, position)| *position);
    let others: Vec<usize> = positions
        .iter()
        .filter(|(id, _)| *id != tab)
        .map(|(_, position)| position - usize::from(*position > from))
        .collect();
    match others.get(to) {
        Some(position) => *position,
        None => others.last().map_or(0, |last| last + 1),
    }
}

/// Where the tabs are for a drag when the others are `width` wide: the
/// `pinned` ones from the start of the strip, then the `others`.
fn groups(pinned: usize, others: usize, width: f32) -> Vec<Group> {
    vec![
        Group {
            count: pinned,
            first: 0.,
            pitch: PINNED + GAP,
        },
        Group {
            count: others,
            first: pinned as f32 * (PINNED + GAP),
            pitch: width + GAP,
        },
    ]
}

/// How far a list of tabs with `room` for them, scrolled by `scrolled`, is to
/// be scrolled to show whole the tab that starts `left` from the first tab's
/// start and is `width` long. It moves by the least that does: a tab that
/// shows whole leaves the list where it is. A tab longer than the room shows
/// its start. The sidebar asks the same of its column of tabs.
pub fn scroll_showing(left: f32, width: f32, room: f32, scrolled: f32) -> f32 {
    scrolled.max(left + width - room).min(left)
}

/// Whether `tab` was moved among the others between two orders of the tabs:
/// it has another place, and the others are as they were. A tab that only
/// follows the others, as one opens, closes or is moved past it, was not. A
/// list of tabs then shows its active tab again; the sidebar asks the same.
pub fn moved(before: &[TabId], after: &[TabId], tab: TabId) -> bool {
    fn others(tabs: &[TabId], tab: TabId) -> impl Iterator<Item = &TabId> {
        tabs.iter().filter(move |other| **other != tab)
    }
    let place = |tabs: &[TabId]| tabs.iter().position(|other| *other == tab);
    match (place(before), place(after)) {
        (Some(was), Some(is)) => was != is && others(before, tab).eq(others(after, tab)),
        _ => false,
    }
}

impl RenderOnce for TabStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            tabs,
            favorites,
            links_over,
            spaces,
            room,
            new_tab,
            on_intent,
        } = self;
        // The favorites take their room first, a square tile each.
        let favorites_room = match favorites.len() {
            0 => 0.,
            count => count as f32 * (HEIGHT + tokens::SPACE_1) - tokens::SPACE_1 + tokens::SPACE_2,
        };
        let room = room - px(favorites_room);
        let favorites = favorites_grid::strip(favorites, HEIGHT, on_intent.clone(), window, cx);
        let active = tabs.iter().find(|tab| tab.active).map(|tab| tab.id);
        // The order the tabs are in, which a drag changes only when its tab
        // is let go.
        let order: Vec<TabId> = tabs.iter().map(|tab| tab.id).collect();
        let rows: Vec<Row> = order.iter().copied().map(Row::Tab).collect();
        let pinned = tabs.iter().filter(|tab| tab.pinned).count();
        // Where each tab is among those of its space, some pinned ones a
        // closed folder holds being left out of the strip.
        let positions: Vec<(TabId, usize)> =
            tabs.iter().map(|tab| (tab.id, tab.position)).collect();
        let others_from = tabs
            .iter()
            .find(|tab| !tab.pinned)
            .or(tabs.last())
            .map_or(0, |tab| tab.position + usize::from(tab.pinned));
        // Links land before each of the others the strip shows, or after
        // the last: a closed group's tabs are not among them.
        let link_positions: Vec<usize> = tabs
            .iter()
            .filter(|tab| !tab.pinned)
            .map(|tab| tab.position)
            .chain(
                tabs.last()
                    .filter(|tab| !tab.pinned)
                    .map(|tab| tab.position + 1),
            )
            .collect();
        // Each space has its own strip: going to another changes all of it
        // at once.
        let keyed = |key: &'static str| match &spaces {
            Some(spaces) => space_bar::keyed(key, spaces),
            None => key.into(),
        };
        let mut tabs = motion::presence(
            keyed("strip-tabs"),
            tabs.into_iter().map(|tab| (tab.id, tab)).collect(),
            Timing::REVEAL,
            window,
            cx,
        );

        // The widths are worked out here, so that the pill knows where each
        // tab is without a frame to measure.
        let switcher = spaces
            .as_ref()
            .and_then(|spaces| space_bar::switcher(spaces, window, cx, on_intent.clone()));
        let tools = if switcher.is_some() { 2. } else { 1. };
        let for_tabs = (f32::from(room) - tools * (TOOL + GAP)).max(0.);
        let shares = |pinned: bool| -> f32 {
            let of_kind = tabs.iter().filter(|tab| tab.item.pinned == pinned);
            of_kind.map(|tab| tab.presence).sum()
        };
        let shared = shared_width(for_tabs, shares(true), shares(false));
        let width_of = |tab: &TabFace| if tab.pinned { PINNED } else { shared };
        let settled = tabs.iter().all(|tab| tab.presence == 1.);

        // The pill glides when the user goes to another tab. When the tabs
        // themselves move (one opens, one closes, one is moved, the window
        // is resized) it stays on its tab.
        let kept = window.use_keyed_state(keyed("strip-kept"), cx, |_, _| Kept::default());
        let (chosen, revealing, scroll) = {
            let kept = kept.read(cx);
            let another = kept.active != active;
            let moved = active.is_some_and(|tab| moved(&kept.order, &order, tab));
            (
                another && kept.active.is_some(),
                kept.revealing || another || moved || kept.room != for_tabs,
                kept.scroll.clone(),
            )
        };

        // A tab that is dragged is drawn where it would land among those of
        // its kind, and the others where that leaves them.
        let slots = Slots {
            axis: Axis::Horizontal,
            scroll: scroll.clone(),
            groups: groups(pinned, order.len() - pinned, shared),
            others_from,
            link_positions,
            onto: Vec::new(),
            // The tabs of a split move together here.
            splits: Vec::new(),
            closed_to_folders: Vec::new(),
            crossing: Vec::new(),
        };
        let drag = TabDrag::of("strip-drag", &rows, &slots, window, cx);
        link_drop::keep_list(&slots);
        let link_line = links_over.as_ref().and_then(|links| {
            let landing = slots.link_landing(links.pointer)?;
            Some(tab_drag::link_line(
                Axis::Horizontal,
                landing.along,
                GAP,
                HEIGHT,
                links.drag,
                window,
                cx,
            ))
        });
        drag.arrange(&mut tabs, |tab| !tab.leaving);
        let carrying_picked = tabs
            .iter()
            .any(|tab| tab.item.picked && drag.carries(tab.item.id));

        let mut left = 0.;
        let mut pill = None;
        let mut placed = Vec::with_capacity(tabs.len());
        for tab in tabs {
            let width = width_of(&tab.item);
            let slot = (width + GAP) * tab.presence;
            // How far from its place the tab is, while a drag has the tabs
            // travel to theirs.
            let offset = drag.offset(tab.item.key("strip-tab-place"), left, window, cx);
            // A tab that is carried has its pill with it, under the pointer.
            if tab.item.active && !tab.leaving && !drag.carries(tab.item.id) {
                pill = Some((left, width * tab.presence, offset));
            }
            left += slot;
            placed.push((tab, width, offset));
        }
        let all_tabs = left;
        let glide = if chosen && settled {
            Timing::GLIDE
        } else {
            Timing::NONE
        };

        // The strip scrolls to show the active tab when that tab or the room
        // changes, and not otherwise: the user may have scrolled away from
        // it. It travels as the pill does, so that the two read as one move,
        // and while tabs open or close it stays on the tab frame by frame.
        let scrolled = -f32::from(scroll.offset().x);
        let showing = match pill {
            Some((left, width, _)) if revealing => scroll_showing(left, width, for_tabs, scrolled),
            _ => scrolled,
        };
        let scrolled = motion::follow("strip-scroll", showing, glide, window, cx);
        scroll.set_offset(point(px(-scrolled), px(0.)));
        kept.update(cx, |kept, _| {
            kept.active = active;
            kept.order = order;
            kept.room = for_tabs;
            kept.revealing = revealing && (scrolled != showing || !settled);
        });

        // The pill is as far from its place as its tab is.
        let pill = pill.map(|(left, width, offset)| {
            (
                motion::follow("strip-pill-left", left, glide, window, cx) + offset,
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
                    .bg(crate::material::chosen(cx))
            }))
            .children(placed.into_iter().map(|(mut tab, width, offset)| {
                // A tab picked with others, carried, takes them along.
                tab.item.carried_along = carrying_picked && tab.item.picked;
                let tab = if drag.carries(tab.item.id) {
                    landing_place(width, cx)
                } else {
                    strip_tab(tab, width, &drag, on_intent.clone(), window, cx)
                };
                div().flex_none().relative().left(px(offset)).child(tab)
            }))
            .children(link_line);
        let place = Rc::new(move |landed: Landed| match landed {
            Landed::Moved { tab, to } => Some(Intent::MoveTab(tab, among_all(&positions, tab, to))),
            landed => landed.as_tabs(),
        });
        let list = drag.landing_on(list, on_intent.clone(), place);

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
            .children(switcher.map(|switcher| div().flex_none().mr(px(GAP)).child(switcher)))
            .children(
                favorites
                    .map(|favorites| div().flex_none().mr(px(tokens::SPACE_2)).child(favorites)),
            )
            .child(div().relative().child(list))
            .child(
                tool("strip-new-tab", IconName::Plus)
                    .tooltip("New tab", new_tab)
                    .on_click(open),
            )
    }
}

/// What a tab of the strip shows of itself when it is `width` wide: its icon,
/// and its title when there is room for one, which a pinned tab never has.
fn face(tab: &TabFace, width: f32, window: &mut Window, cx: &mut App) -> Div {
    let icon = div()
        .relative()
        .flex_none()
        .size(px(SITE_ICON))
        .child(tab.icon(SITE_ICON, window, cx));
    let face = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(HEIGHT))
        .rounded(px(tokens::RADIUS_CHIP))
        .overflow_hidden()
        .font_weight(FontWeight::MEDIUM);
    if width >= TITLED_FROM {
        face.pl(px(INSET))
            .pr(px(CLOSE_ROOM))
            .child(icon)
            .child(div().flex_1().min_w_0().truncate().child(tab.title.clone()))
            .children(tab.tidied_mark(1., cx))
    } else {
        // A pinned tab shows its icon alone: what its page says is unread
        // is a dot over its corner.
        face.justify_center()
            .child(icon.children(tab.unread_corner(1., cx)))
    }
}

/// A tab as it is carried under the pointer: its face, lifted off the strip.
fn carried(tab: &TabFace, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = cx.theme().colors();
    let shadows = cx.theme().shadows();
    div()
        .rounded(px(tokens::RADIUS_CHIP))
        .bg(colors.surface)
        .elevated(px(tokens::RADIUS_CHIP), elevation(shadows.raised))
        // Nothing of the shell is around it to take these from.
        .font_family(cx.theme().font_family())
        .text_size(px(tokens::TEXT_SM))
        .text_color(colors.ink)
        .flex()
        .items_center()
        .child(face(tab, width, window, cx).w(px(width)))
        // Picked with others, it says how many it carries.
        .children(
            tab.carried_count()
                .map(|count| div().flex_none().pr(px(INSET)).child(count)),
        )
        .into_any_element()
}

/// The place a carried tab would land at, kept empty for it: the fill of the
/// current item, with no tab on it.
fn landing_place(width: f32, cx: &App) -> AnyElement {
    div()
        .w(px(width))
        .h(px(HEIGHT))
        .mr(px(GAP))
        .rounded(px(tokens::RADIUS_CHIP))
        .bg(cx.theme().colors().hover_2)
        .into_any_element()
}

/// A tab of a split, at `end` of it, in a slot of `slot` with the gap after
/// it: the tabs of a split are drawn as one, a hairline around them all and
/// no corner between them. Each but the last reaches over the gap after it,
/// to the next.
fn in_split(
    face: gpui::Stateful<Div>,
    end: Option<SplitEnd>,
    slot: f32,
    cx: &App,
) -> gpui::Stateful<Div> {
    let Some(end) = end else {
        return face;
    };
    let radius = px(tokens::RADIUS_CHIP);
    let outline = div()
        .absolute()
        .inset_0()
        .border_color(cx.theme().colors().line)
        .border_t_1()
        .border_b_1();
    let (face, outline) = match end {
        SplitEnd::First => (
            face.rounded_r(px(0.)),
            outline.border_l_1().rounded_l(radius),
        ),
        SplitEnd::Middle => (face.rounded(px(0.)), outline),
        SplitEnd::Last => (
            face.rounded_l(px(0.)),
            outline.border_r_1().rounded_r(radius),
        ),
    };
    let face = match end {
        SplitEnd::Last => face,
        SplitEnd::First | SplitEnd::Middle => face.w(px(slot)).mr(px(0.)),
    };
    face.child(outline)
}

/// One tab of the strip, in the room its presence gives it.
fn strip_tab(
    tab: Present<TabFace>,
    width: f32,
    drag: &TabDrag,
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
        Timing::BASE,
        window,
        cx,
    );
    // A tab shown beside the active one is in view too, if not the one the
    // keys are in.
    let beside = motion::follow(
        tab.key("strip-tab-beside"),
        if tab.beside { 1. } else { 0. },
        Timing::BASE,
        window,
        cx,
    );
    // A tab picked with others is washed with the accent, and drawn faint
    // while another of them is carried, which takes it along.
    let picked = tab.picked(window, cx);
    let along = motion::follow(
        tab.key("strip-tab-carried-along"),
        if tab.carried_along {
            crate::tab_face::CARRIED_ALONG
        } else {
            1.
        },
        Timing::FAST,
        window,
        cx,
    );
    let (hovered, on_hover) = motion::hover(tab.key("strip-tab-hover"), window, cx);
    let titled = width >= TITLED_FROM;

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
    let title = tab.told();
    // While a tab is carried nothing tells a title.
    let under_menu = tab.under_menu;
    let hinted = !under_menu && !drag.is_on();
    // The tab is dragged by all of it but its close button.
    let grip = drag.grip(
        tab.key("strip-tab-grip"),
        id,
        if titled { CLOSE_ROOM } else { 0. },
        {
            let tab = tab.clone();
            move |window, cx| carried(&tab, width, window, cx)
        },
    );

    let face_id = tab.key("strip-tab");
    face(&tab, width, window, cx)
        .id(face_id.clone())
        .relative()
        .w(px(width * presence))
        .mr(px(GAP * presence))
        .opacity(presence * along)
        .rounded(px(tokens::RADIUS_CHIP))
        .bg(TabFace::picked_fill(
            faded(colors.hover, beside * (1. - active)),
            picked,
            cx,
        ))
        .map(|face| in_split(face, tab.split, (width + GAP) * presence, cx))
        // Hover is a colour, as on every single-choice strip.
        .text_color(mix(
            colors.ink_2,
            colors.ink,
            active.max(hovered).max(beside).max(picked),
        ))
        .cursor_pointer()
        .on_hover(on_hover)
        // A key's command about one tab acts on the tab under the pointer.
        .child(crate::aimed_tab::mark(id))
        .when(titled && !leaving, |tab| tab.child(close))
        .when(!leaving, |tab| {
            // A second click names the tab, in the card by the pointer:
            // the strip has no room to write in.
            let activate = {
                let on_intent = on_intent.clone();
                move |event: &ClickEvent, window: &mut Window, cx: &mut App| match event
                    .click_count()
                {
                    2 => {
                        let at = window.mouse_position();
                        let asked = crate::tab_name::TabNameAsk::Rename(id, Some(at));
                        on_intent(Intent::TabName(asked), window, cx)
                    }
                    // With `Ctrl` or `Shift` held, a click picks it with
                    // others.
                    _ => on_intent(
                        Intent::PickTab(id, crate::tab_face::pick_of(event, cx)),
                        window,
                        cx,
                    ),
                }
            };
            // From the keyboard, Tab reaches it, Enter or Space shows it and
            // Delete closes it. The strip cuts what reaches past a tab: the
            // ring is inside its edge.
            let closing = on_intent.clone();
            focus::pressable(tab, &face_id, tokens::RADIUS_CHIP, window, cx)
                .on_key_down(move |event, window, cx| {
                    let key = event.keystroke.key.as_str();
                    if matches!(key, "delete" | "backspace")
                        && !event.keystroke.modifiers.modified()
                    {
                        cx.stop_propagation();
                        closing(Intent::Close(id), window, cx);
                    }
                })
                .when(hinted, |tab| {
                    tab.tooltip(move |_, cx| Tooltip::build(title.clone(), None, cx))
                })
                .on_click(activate)
                .on_mouse_down(MouseButton::Middle, {
                    let on_intent = on_intent.clone();
                    move |_, window, cx| on_intent(Intent::Close(id), window, cx)
                })
                // The other button asks for the tab's menu, where the pointer
                // is. With a menu open, it moves the menu here.
                .map(|tab| {
                    context_menu::asking(tab, under_menu, move |at, window, cx| {
                        on_intent(Intent::OpenTabMenu(id, at), window, cx)
                    })
                })
                .child(grip)
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_moved_in_the_strip_lands_among_all_the_tabs_where_it_was_let_go() {
        let tab = |id| TabId::from_u64(id);
        // The strip shows the tabs at 0, 3, 4 and 5: two pinned ones in a
        // closed folder are left out.
        let shown = [(tab(1), 0), (tab(4), 3), (tab(5), 4), (tab(6), 5)];
        // The first moved to the third place of the strip: before the tab
        // at 5, which is at 4 without it.
        assert_eq!(among_all(&shown, tab(1), 2), 4);
        // The last moved to the second place: before the tab at 3.
        assert_eq!(among_all(&shown, tab(6), 1), 3);
        // To the end: after the last.
        assert_eq!(among_all(&shown, tab(4), 3), 5);
    }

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
    fn the_other_tabs_share_the_room_the_pinned_ones_leave() {
        // Two pinned tabs take 76 of the room, and ten others share the rest.
        assert_eq!(shared_width(1096., 2., 10.), 100.);
        assert_eq!(shared_width(1096., 0., 10.), tab_width(1096., 10.));
        // With room to spare the others are as wide as ever.
        assert_eq!(shared_width(1200., 2., 3.), WIDEST);
        // Pinned tabs that take all the room leave the others the least a
        // tab needs: the strip scrolls.
        assert_eq!(shared_width(300., 10., 4.), NARROWEST);
        // A pinned tab that arrives takes its room as it comes.
        let width = shared_width(1096., 2.5, 10.);
        assert!(width < 100. && width > 97.);
    }

    #[test]
    fn a_drag_has_the_others_after_the_pinned_tabs() {
        let groups = groups(2, 3, 120.);
        assert_eq!(
            groups,
            [
                Group {
                    count: 2,
                    first: 0.,
                    pitch: 38.,
                },
                Group {
                    count: 3,
                    first: 76.,
                    pitch: 122.,
                },
            ]
        );
        // Without pinned tabs the others start the strip.
        assert_eq!(super::groups(0, 3, 120.)[1].first, 0.);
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

    fn ids(tabs: &[u64]) -> Vec<TabId> {
        tabs.iter().copied().map(TabId::from_u64).collect()
    }

    #[test]
    fn a_tab_at_another_place_among_the_same_others_was_moved() {
        let tab = TabId::from_u64(2);
        assert!(moved(&ids(&[1, 2, 3]), &ids(&[1, 3, 2]), tab));
        assert!(moved(&ids(&[1, 2, 3]), &ids(&[2, 1, 3]), tab));
        assert!(!moved(&ids(&[1, 2, 3]), &ids(&[1, 2, 3]), tab));
        // The first time the tabs are drawn, nothing was anywhere before.
        assert!(!moved(&[], &ids(&[1, 2, 3]), tab));
    }

    #[test]
    fn a_tab_that_follows_the_others_was_not_moved() {
        let tab = TabId::from_u64(2);
        // One closes before it, one opens before it.
        assert!(!moved(&ids(&[1, 2, 3]), &ids(&[2, 3]), tab));
        assert!(!moved(&ids(&[1, 2, 3]), &ids(&[4, 1, 2, 3]), tab));
        // Another is moved past it: that one was moved, not this one.
        assert!(!moved(&ids(&[1, 2, 3, 4]), &ids(&[4, 1, 2, 3]), tab));
        assert!(moved(
            &ids(&[1, 2, 3, 4]),
            &ids(&[4, 1, 2, 3]),
            TabId::from_u64(4)
        ));
        // It closes.
        assert!(!moved(&ids(&[1, 2, 3]), &ids(&[1, 3]), tab));
    }

    #[test]
    fn a_tab_wider_than_the_room_shows_its_start() {
        assert_eq!(scroll_showing(76., 36., 20., 0.), 76.);
        assert_eq!(scroll_showing(76., 36., 0., 500.), 76.);
    }
}
