//! The row at the foot of the sidebar for what plays in a tab out of view,
//! as Arc has one: the tab's icon, what plays and by whom (or the page and
//! its site, when the page names nothing), a button that plays or pauses
//! it, and one that mutes the tab. The rest of the row goes to the tab.
//!
//! It is a card, as macOS shows what plays: a surface on a hairline ring
//! that stands off the sidebar's canvas, the site's icon on a tile of its
//! own, the title over who plays it. The tabs' rows are flat, on the
//! canvas; this one is a thing apart from them, and shows it in light as
//! in dark, where a ring alone is lost.
//!
//! What plays is told by the title: in ink while it plays, a step back
//! while it is paused, fading from one to the other as the button changes.
//! The button that plays or pauses is the row's one control at rest; the
//! one that mutes comes with the pointer, and stays, in ink, while the tab
//! is muted.
//!
//! With several tabs out of view that have something to play, the cards
//! make a deck: the front is for what last began to play, and the others
//! wait behind it, their edges showing over it. Resting on the deck fans
//! it out over the tabs, each card whole with its own buttons; leaving it
//! folds it back. The front holds still the while: it is what the pointer
//! came for.
//!
//! It opens its room as it comes and gives it back as it goes (see
//! [`motion::presence`]): a card fades in as it rises into its place, and
//! fades as it sinks on its way out. It fades with the sidebar's texts as
//! the sidebar folds: a rail has no room for it.

use crate::{
    shell::{Intent, IntentHandler},
    sidebar::GLYPH,
    tab_face::TabFace,
};
use browser_core::TabId;
use engine::MediaControl;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, Shape,
    css_shadow, elevation, focus,
    motion::{self, Timing, mix},
    tokens,
};
use gpui::{
    Anchor, AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, anchored, deferred, div,
    point, prelude::FluentBuilder as _, px,
};

/// The height of the row: the tile and the room around it, which holds
/// two lines of text.
const HEIGHT: f32 = 44.;
/// The tile the tab's icon sits on, as an album's cover would.
const TILE: f32 = 28.;
/// The room between the card's edge and the tile, and between the tile
/// and the text: the tile stands as far from the edge on every side.
const INSET: f32 = (HEIGHT - TILE) / 2.;
/// The gap the sidebar leaves between what it holds, which the row opens
/// and closes with its own room.
const SIDEBAR_GAP: f32 = tokens::SPACE_2;
/// The width of a button of the row: an icon button of fndn's smallest
/// size, square.
const BUTTON: f32 = 24.;
/// The room between the card's edge and the last button: it stands as far
/// from the edge on every side, as the tile does on the other end.
const BUTTON_INSET: f32 = (HEIGHT - BUTTON) / 2.;
/// The lines of the title and of who plays it, set close: the two read as
/// one block, centred in the card with room over and under it.
const TITLE_LINE: f32 = 16.;
const DETAIL_LINE: f32 = 15.;
/// How long the pointer rests on the title before it is told whole: as
/// long as GPUI's tooltips wait.
const TELL_REST: std::time::Duration = std::time::Duration::from_millis(500);
/// The room between the lines of what is told whole; three times it
/// between the tooltip and the card.
const TELL_GAP: f32 = 2.;
/// The width of what is told whole, and the line its title wraps on.
const TELL_WIDTH: f32 = 240.;
const TELL_TITLE_LINE: f32 = 18.;
/// How far the card rises into its place as it comes, and sinks as it goes.
const RISE: f32 = tokens::SPACE_2;
/// How much of the way out is left when the card is gone.
const GONE_BY: f32 = 0.3;
/// At rest, how much higher each card behind the front stands than the
/// one before it, and how much narrower it is on each side: its edge.
const EDGE: f32 = 6.;
const EDGE_INSET: f32 = 6.;
/// How many edges show behind the front at most: the deck says there is
/// more, not how many.
const EDGES: usize = 2;
/// The gap between the cards of the deck fanned out.
const FAN_GAP: f32 = 6.;
/// The names of a card's buttons, each kept whatever it shows, which the
/// keys go to.
const PLAY: &str = "media-row-play";
const MUTE: &str = "media-row-mute";
const BUTTONS: [&str; 2] = [PLAY, MUTE];
/// How long the pointer rests on the deck before it fans out: crossing it
/// on the way to the spaces does not.
const FAN_REST: std::time::Duration = std::time::Duration::from_millis(150);

/// What the row shows.
#[derive(Clone)]
pub struct MediaRow {
    pub face: TabFace,
    /// What plays, or the page's title.
    pub title: SharedString,
    /// Who plays it, or the page's site.
    pub detail: SharedString,
    /// Something plays: the button pauses it.
    pub playing: bool,
    /// There is something to play or pause: the page's media elements.
    /// A page heard only through Web Audio has none to offer.
    pub can_play: bool,
    pub muted: bool,
}

impl MediaRow {
    /// Whether what the row is for goes on: it plays, or it is heard and
    /// cannot be paused from here.
    fn live(&self) -> bool {
        self.playing || !self.can_play
    }
}

/// The deck, as its cards come, stay and go; `rows` is its cards, the
/// front first, and `copy` how much of the sidebar's texts shows as it
/// folds. Nothing once they are gone, or folded.
pub fn foot(
    rows: Vec<MediaRow>,
    copy: f32,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    // Resting on the deck fans it out; leaving it folds it back.
    let (fanning, on_fan) = motion::hover_after("media-deck-fan", FAN_REST, window, cx);
    // While the pointer is on the deck its order holds: a card paused
    // there does not go behind the others under the pointer. A card that
    // comes meanwhile goes to the back, and one that goes leaves its place.
    let (held, on_hold) = motion::hover("media-deck-hold", window, cx);
    // The keys on a button of the deck fan it out as resting on it does,
    // and hold its order as the pointer does, for as long as they are
    // there, whatever the pointer does meanwhile. They reach the front's
    // buttons first; fanned, those of the cards over it, above them in
    // the order the keys go.
    let keyed = rows.iter().any(|row| {
        BUTTONS
            .iter()
            .any(|name| focus::handle(&row.face.key(name), true, window, cx).is_focused(window))
    });
    let held = if keyed { 1. } else { held };
    let order = window.use_keyed_state("media-deck-order", cx, |_, _| Vec::<TabId>::new());
    let tabs: Vec<TabId> = rows.iter().map(|row| row.face.id).collect();
    let order = order.update(cx, |order, _| {
        if held > 0. {
            order.retain(|tab| tabs.contains(tab));
            for tab in &tabs {
                if !order.contains(tab) {
                    order.push(*tab);
                }
            }
        } else {
            order.clone_from(&tabs);
        }
        order.clone()
    });
    let mut rows = rows;
    rows.sort_by_key(|row| order.iter().position(|tab| *tab == row.face.id));
    let count = rows.len();

    let present = motion::presence(
        "media-row-present",
        rows.into_iter().map(|row| (row.face.id, row)).collect(),
        Timing::REVEAL,
        window,
        cx,
    );
    // The room the deck takes at rest: the front card, and the edges of
    // those behind it. Fanned out, the cards lie over the tabs and take
    // no more.
    let edges = count.saturating_sub(1).min(EDGES) as f32;
    let rest = motion::follow(
        "media-deck-rest",
        if count > 0 { HEIGHT + EDGE * edges } else { 0. },
        Timing::REVEAL,
        window,
        cx,
    );
    let fan = motion::follow(
        "media-deck-fanned",
        if (fanning > 0. || keyed) && count > 1 {
            1.
        } else {
            0.
        },
        // What the keys do is there at once.
        Timing::MOVE.unless(window.last_input_was_keyboard()),
        window,
        cx,
    );
    if copy <= 0. || present.is_empty() {
        return None;
    }
    let fanned = HEIGHT + (HEIGHT + FAN_GAP) * present.len().saturating_sub(1) as f32;

    let mut cards: Vec<_> = present
        .into_iter()
        .enumerate()
        .map(|(at, present)| {
            let place = motion::follow(
                present.item.face.key("media-deck-place"),
                at as f32,
                Timing::MOVE,
                window,
                cx,
            );
            (place, present)
        })
        .collect();
    // The front is drawn last, over those behind it.
    cards.sort_by(|(a, _), (b, _)| b.total_cmp(a));
    let cards: Vec<_> = cards
        .into_iter()
        .map(|(place, present)| {
            let leaving = present.leaving;
            // Going, it is gone before its room is: a card fading over the
            // whole of the way out lingers as a ghost.
            let shown = match leaving {
                true => ((present.presence - GONE_BY) / (1. - GONE_BY)).max(0.),
                false => present.presence,
            };
            // At rest a card behind stands an edge higher and narrower
            // than the one before it; fanned, a card's height and a gap
            // higher. A card comes rising the last few pixels into its
            // place, and goes sinking.
            let depth = place.min(EDGES as f32);
            let bottom =
                EDGE * depth * (1. - fan) + (HEIGHT + FAN_GAP) * place * fan - RISE * (1. - shown);
            let inset = EDGE_INSET * depth * (1. - fan);
            // Past the edges, a card shows only fanned out.
            let seen = (EDGES as f32 + 1. - place).clamp(0., 1.).max(fan);
            let behind = place.min(1.) * (1. - fan);
            let lifted = place.min(1.) * fan;
            div()
                .absolute()
                .left(px(inset))
                .right(px(inset))
                .bottom(px(bottom))
                .opacity(shown * seen * copy)
                .child(draw(
                    present.item,
                    Place {
                        leaving,
                        behind,
                        lifted,
                        in_deck: count > 1,
                    },
                    on_intent.clone(),
                    window,
                    cx,
                ))
        })
        .collect();
    // One area holds the cards, the gaps between them included, so that
    // the pointer crossing a gap does not fold the deck.
    let area = div()
        .id("media-deck")
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(rest + (fanned - rest).max(0.) * fan))
        .on_hover(move |hovering, window, cx| {
            on_fan(hovering, window, cx);
            on_hold(hovering, window, cx);
        })
        .children(cards);
    // The sidebar puts its gap over the deck as soon as there is one: the
    // deck takes it back while it has less than a card's room, so that the
    // gap opens with it and nothing over it jumps as it comes or once it
    // is gone.
    Some(
        div()
            .relative()
            .flex_none()
            .h(px(rest))
            .mt(px(-SIDEBAR_GAP * (1. - (rest / HEIGHT).min(1.))))
            .child(area)
            .into_any_element(),
    )
}

/// Where a card of the deck is, for how it is drawn.
struct Place {
    /// It is on its way out, and takes no input.
    leaving: bool,
    /// From 0 to 1, how far it lies behind the front, the deck at rest:
    /// only its edge shows, and its buttons are out of reach.
    behind: f32,
    /// From 0 to 1, how far it is lifted over the tabs, the deck fanned.
    lifted: f32,
    /// It is one card of several.
    in_deck: bool,
}

fn draw(
    row: MediaRow,
    place: Place,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let colors = cx.theme().colors();
    let tab: TabId = row.face.id;
    let leaving = place.leaving;
    // Behind the front, the card's buttons are hidden: the keys go by them.
    let reachable = place.behind < 0.5;
    let (hovered, on_hover) = motion::hover(row.face.key("media-row-hover"), window, cx);
    // Behind the front, or on its way out from behind it, the card lies
    // under the pointer that is on the front: it is not hovered until it
    // is out.
    let hovered = if place.behind > 0. { 0. } else { hovered };
    // A change the keys made is there at once.
    let at_once = window.last_input_was_keyboard();
    let live = motion::follow(
        row.face.key("media-row-live"),
        if row.live() { 1. } else { 0. },
        Timing::BASE.unless(at_once),
        window,
        cx,
    );
    // Each button keeps one name whatever it shows, so that the keys stay
    // on it as it turns from one to the other.
    let button = |name: &'static str, icon: IconName, label: &'static str, intent: Intent| {
        let on_intent = on_intent.clone();
        Button::new(row.face.key(name))
            .icon(icon)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .tooltip(label, None::<SharedString>)
            .tab_stop(reachable)
            .on_click(move |_, window, cx| {
                // The row under the button would take the click as its own.
                cx.stop_propagation();
                on_intent(intent.clone(), window, cx);
            })
    };
    // The buttons' places in the order of the keys are kept here and not
    // by the buttons, under the same names the deck looks for them by:
    // see [`BUTTONS`].
    let play_keys = focus::handle(&row.face.key(PLAY), reachable, window, cx);
    // Playing and pausing is what the row is for: its button is in ink.
    let play = row.can_play.then(|| {
        match row.playing {
            true => button(
                PLAY,
                IconName::Pause,
                "Pause",
                Intent::ControlMedia(tab, MediaControl::Pause),
            ),
            false => button(
                PLAY,
                IconName::Play,
                "Play",
                Intent::ControlMedia(tab, MediaControl::Play),
            ),
        }
        .keys(&play_keys)
    });
    // Muting is done now and then: the mute button keeps out of the way
    // until the pointer comes over the card or the keys come to it, and
    // leaves its room to the title meanwhile. A muted tab keeps it, in ink:
    // a switch that is on, which says so without the pointer.
    let mute_id = row.face.key(MUTE);
    let mute_keys = focus::handle(&mute_id, reachable, window, cx);
    let kept = motion::follow(
        row.face.key("media-row-mute-kept"),
        if row.muted { 1. } else { 0. },
        Timing::FAST.unless(at_once),
        window,
        cx,
    );
    let shown = match focus::shows(&mute_keys, window) {
        true => 1.,
        false => hovered.max(kept),
    };
    let mute = match row.muted {
        true => button(
            MUTE,
            IconName::SpeakerSlash,
            "Unmute tab",
            Intent::ToggleMuted(tab),
        ),
        false => button(
            MUTE,
            IconName::SpeakerHigh,
            "Mute tab",
            Intent::ToggleMuted(tab),
        )
        .muted(),
    }
    .keys(&mute_keys);
    // Its room opens leftward as it fades in, the button held against the
    // one that plays. The room clips it only on the way: the ring the keys
    // put around it reaches past it.
    let mute = div()
        .flex()
        .justify_end()
        .flex_none()
        .w(px(BUTTON * shown))
        .opacity(shown)
        .when(shown < 1., |room| room.overflow_hidden())
        .child(div().flex_none().w(px(BUTTON)).child(mute));
    // Resting on the title tells all of what plays, as resting on a tab's
    // row tells its whole title: the card cuts both lines short. Only the
    // text tells it, so that the buttons' own tooltips never meet it, and
    // it shows over the card, its lines whole, and not at the pointer,
    // where it would cover the card and its buttons.
    let (told, on_tell) =
        motion::hover_after(row.face.key("media-row-tell"), TELL_REST, window, cx);
    let tell = (told > 0. && !leaving && reachable).then(|| {
        // A card of its own, as the deck's are: the site's icon on its
        // tile, the title whole, who plays it, and the tab it plays in when
        // that says more.
        let page = row.face.title.clone();
        let page = (page != row.title && page != row.detail && !page.is_empty()).then_some(page);
        let chip = div()
            .flex()
            .items_start()
            .gap(px(INSET))
            .w(px(TELL_WIDTH))
            .p(px(INSET))
            .pr(px(tokens::SPACE_3))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .font_family(cx.theme().font_family())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(TILE))
                    .rounded(px(tokens::RADIUS_CHIP))
                    .bg(colors.hover)
                    .child(row.face.icon(GLYPH, window, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .line_height(px(TELL_TITLE_LINE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink)
                            .child(row.title.clone()),
                    )
                    .when(!row.detail.is_empty(), |text| {
                        text.child(
                            div()
                                .text_size(px(tokens::TEXT_XS))
                                .line_height(px(DETAIL_LINE))
                                .text_color(colors.ink_2)
                                .child(row.detail.clone()),
                        )
                    })
                    .when_some(page, |text, page| {
                        text.child(
                            div()
                                .pt(px(TELL_GAP * 2.))
                                .truncate()
                                .text_size(px(tokens::TEXT_XS))
                                .line_height(px(DETAIL_LINE))
                                .text_color(colors.ink_3)
                                .child(page),
                        )
                    }),
            )
            .elevated(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().overlay),
            );
        // Alone, over the card; in a deck, where another card is over it,
        // beside it.
        let (at, anchor, offset) = match place.in_deck {
            false => (
                div().absolute().top_0().left_0(),
                Anchor::BottomLeft,
                point(px(0.), px(-TELL_GAP * 3.)),
            ),
            true => (
                div().absolute().top_0().right_0(),
                Anchor::TopLeft,
                point(px(TELL_GAP * 3.), px(0.)),
            ),
        };
        at.child(
            deferred(
                anchored()
                    .anchor(anchor)
                    .offset(offset)
                    .snap_to_window()
                    .child(div().opacity(told).child(chip)),
            )
            .with_priority(1),
        )
    });
    // The ring firms under the pointer, and on a card behind the front,
    // whose edge is all that shows of it. Lifted over the tabs, the card
    // takes the raised elevation's shadow under its ring.
    // In a deck the cards stand out more, as layers: their ring firms,
    // and each casts the small shadow of fndn's buttons on the one behind
    // it. Lifted over the tabs, a card casts the raised elevation's shadow
    // instead. The ring firms too under the pointer.
    let stacked = if place.in_deck { 1. } else { 0. };
    let shadows = cx.theme().shadows();
    let mut ring = vec![css_shadow(
        mix(colors.line, colors.line_strong, hovered.max(stacked)),
        0.,
        0.,
        0.,
        1.,
    )];
    let cast = |layers, amount: f32| {
        elevation(layers)
            .into_iter()
            .skip(1)
            .map(move |mut shadow| {
                shadow.color.a *= amount;
                shadow
            })
    };
    ring.extend(cast(shadows.btn, stacked * (1. - place.lifted)));
    ring.extend(cast(shadows.raised, place.lifted));
    let shadows = ring;
    let icon = row.face.icon(GLYPH, window, cx);
    div()
        .id(row.face.key("media-row"))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(INSET))
        .h(px(HEIGHT))
        .pl(px(INSET))
        .pr(px(BUTTON_INSET))
        .rounded(px(tokens::RADIUS_CONTROL))
        // The fill holds under the pointer: the hover grey is the canvas's
        // own in light, and the card would sink into it. Its ring firms and
        // its tile darkens instead; pressed, it sinks to the inset fill.
        .bg(colors.surface)
        .cursor_pointer()
        .active(|row| row.bg(colors.inset))
        .on_hover(on_hover)
        // Enter and Space press the button that has the keys, and reach
        // nothing around the card: the sidebar's rows have keys of their
        // own.
        .on_key_down(|event, _, cx| {
            if focus::presses(event) {
                cx.stop_propagation();
            }
        })
        .children(tell)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(TILE))
                .rounded(px(tokens::RADIUS_CHIP))
                .bg(mix(colors.hover, colors.hover_2, hovered))
                .child(icon),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .id(row.face.key("media-row-text"))
                .flex_1()
                .min_w_0()
                .gap(px(1.))
                .on_hover(move |hovering, window, cx| on_tell(hovering, window, cx))
                .child(
                    div()
                        .truncate()
                        .text_size(px(tokens::TEXT_SM))
                        .line_height(px(TITLE_LINE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(mix(colors.ink_2, colors.ink, live))
                        .child(row.title),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(tokens::TEXT_XS))
                        .line_height(px(DETAIL_LINE))
                        .text_color(colors.ink_2)
                        .child(row.detail),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                // Play or pause holds the end of the card, where the
                // pointer goes for it: mute opens its room on its left and
                // moves nothing that is aimed at.
                .child(mute)
                .children(play),
        )
        .when(!leaving, |element| {
            element.on_click(move |_, window, cx| on_intent(Intent::Activate(tab), window, cx))
        })
        // The ring is the card's edge, over what it holds.
        .elevated(px(tokens::RADIUS_CONTROL), shadows)
}
