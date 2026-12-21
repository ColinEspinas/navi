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
//! It opens its room as it comes and gives it back as it goes (see
//! [`motion::presence`]): the room opens, then the card fades in as it
//! rises into it; it fades as it sinks before the room closes. It fades
//! with the sidebar's texts as the sidebar folds: a rail has no room for
//! it.

use crate::{
    shell::{Intent, IntentHandler},
    sidebar::GLYPH,
    tab_face::TabFace,
};
use browser_core::TabId;
use engine::MediaControl;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, Shape,
    css_shadow, focus,
    motion::{self, Timing, mix},
    tokens, tooltip_chip,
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
/// How far the card rises into its place as it comes, and sinks as it goes.
const RISE: f32 = tokens::SPACE_2;
/// Of the way in, the share over which the room opens...
const OPENS_BY: f32 = 0.5;
/// ...and where the card starts to show. The way out is the way in
/// backwards, and its curve is quick at first: the card is gone early, and
/// the room, which shows nothing, closes after it.
const SHOWS_FROM: f32 = 0.35;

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

/// The row, as it comes, stays and goes; `copy` is how much of the
/// sidebar's texts shows as it folds. Nothing once it is gone, or folded.
pub fn foot(
    row: Option<MediaRow>,
    copy: f32,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let present = motion::presence(
        "media-row-present",
        row.into_iter().map(|row| (row.face.id, row)).collect(),
        Timing::REVEAL,
        window,
        cx,
    );
    if copy <= 0. || present.is_empty() {
        return None;
    }
    // The sidebar puts its gap over the row as soon as there is one: the
    // row takes it back while it has less than its room, so that the gap
    // opens with it and nothing over it jumps as it comes or once it is
    // gone.
    let room: f32 = present
        .iter()
        .map(|present| opening(present.presence))
        .sum();
    let rows = present.into_iter().map(|present| {
        let leaving = present.leaving;
        let shown = showing(present.presence);
        // The room opens first and the card comes into it whole, fading in
        // as it rises the last few pixels; it goes the way it came, fading
        // as it sinks, before the room closes. Nothing clips it on the way.
        div()
            .flex()
            .flex_col()
            .justify_end()
            .flex_none()
            .h(px(HEIGHT * opening(present.presence)))
            .child(
                div()
                    .relative()
                    .top(px(RISE * (1. - shown)))
                    .opacity(shown * copy)
                    .child(draw(present.item, leaving, on_intent.clone(), window, cx)),
            )
    });
    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .mt(px(-SIDEBAR_GAP * (1. - room.min(1.))))
            .children(rows)
            .into_any_element(),
    )
}

/// How far the row's room is open, as the row comes: it opens over the
/// first half of the way, before the card shows.
fn opening(presence: f32) -> f32 {
    (presence / OPENS_BY).min(1.)
}

/// How far the card shows: it starts as its room is nearly open, and as it
/// goes it is gone before its room starts to close.
fn showing(presence: f32) -> f32 {
    ((presence - SHOWS_FROM) / (1. - SHOWS_FROM)).clamp(0., 1.)
}

fn draw(
    row: MediaRow,
    leaving: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let colors = cx.theme().colors();
    let tab: TabId = row.face.id;
    let (hovered, on_hover) = motion::hover(row.face.key("media-row-hover"), window, cx);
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
            .on_click(move |_, window, cx| {
                // The row under the button would take the click as its own.
                cx.stop_propagation();
                on_intent(intent.clone(), window, cx);
            })
    };
    // Playing and pausing is what the row is for: its button is in ink.
    let play = row.can_play.then(|| match row.playing {
        true => button(
            "media-row-play",
            IconName::Pause,
            "Pause",
            Intent::ControlMedia(tab, MediaControl::Pause),
        ),
        false => button(
            "media-row-play",
            IconName::Play,
            "Play",
            Intent::ControlMedia(tab, MediaControl::Play),
        ),
    });
    // Muting is done now and then: the mute button keeps out of the way
    // until the pointer comes over the card or the keys come to it, and
    // leaves its room to the title meanwhile. A muted tab keeps it, in ink:
    // a switch that is on, which says so without the pointer.
    let mute_id = row.face.key("media-row-mute");
    let mute_keys = focus::handle(&mute_id, true, window, cx);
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
            "media-row-mute",
            IconName::SpeakerSlash,
            "Unmute tab",
            Intent::ToggleMuted(tab),
        ),
        false => button(
            "media-row-mute",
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
    let tell = (told > 0. && !leaving).then(|| {
        let chip = tooltip_chip(row.title.clone(), None, cx)
            .flex_col()
            .items_start()
            .gap(px(TELL_GAP))
            .when(!row.detail.is_empty(), |chip| {
                chip.child(
                    div()
                        .text_color(colors.tooltip_muted)
                        .child(row.detail.clone()),
                )
            });
        div().absolute().top_0().left_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomLeft)
                    .offset(point(px(0.), px(-TELL_GAP * 3.)))
                    .snap_to_window()
                    .child(div().opacity(told).child(chip)),
            )
            .with_priority(1),
        )
    });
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
        .elevated(
            px(tokens::RADIUS_CONTROL),
            vec![css_shadow(
                mix(colors.line, colors.line_strong, hovered),
                0.,
                0.,
                0.,
                1.,
            )],
        )
}
