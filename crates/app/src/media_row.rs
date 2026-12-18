//! The row at the foot of the sidebar for what plays in a tab out of view,
//! as Arc has one: the tab's icon, what plays and by whom (or the page and
//! its site, when the page names nothing), a button that plays or pauses
//! it, and one that mutes the tab. The rest of the row goes to the tab.
//!
//! It is drawn as the sidebar's rows are, flat, with a hairline around it
//! that sets it apart from the tabs. It opens its room as it comes and
//! gives it back as it goes (see [`motion::presence`]), and fades with the
//! sidebar's texts as the sidebar folds: a rail has no room for it.

use crate::{
    shell::{Intent, IntentHandler},
    sidebar::{GLYPH, ROW_INSET},
    tab_face::TabFace,
};
use browser_core::TabId;
use engine::MediaControl;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Shape,
    motion::{self, Timing, faded},
    tokens,
};
use gpui::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

/// The height of the row: two lines of text and the room around them.
const HEIGHT: f32 = 44.;
/// The box the tab's icon sits in, as in the rows of the tabs.
const GLYPH_BOX: f32 = 20.;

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
    let rows = present.into_iter().map(|present| {
        let leaving = present.leaving;
        div()
            .flex_none()
            .h(px(HEIGHT * present.presence))
            .overflow_hidden()
            .opacity(present.presence * copy)
            .child(draw(present.item, leaving, on_intent.clone(), window, cx))
    });
    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .children(rows)
            .into_any_element(),
    )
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
    let button = |name: &'static str, icon: IconName, label: &'static str, intent: Intent| {
        let on_intent = on_intent.clone();
        Button::new(row.face.key(name))
            .icon(icon)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .muted()
            .tooltip(label, None::<SharedString>)
            .on_click(move |_, window, cx| {
                // The row under the button would take the click as its own.
                cx.stop_propagation();
                on_intent(intent.clone(), window, cx);
            })
    };
    let play = row.can_play.then(|| match row.playing {
        true => button(
            "media-row-pause",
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
    let mute = match row.muted {
        true => button(
            "media-row-unmute",
            IconName::SpeakerSlash,
            "Unmute tab",
            Intent::ToggleMuted(tab),
        ),
        false => button(
            "media-row-mute",
            IconName::SpeakerHigh,
            "Mute tab",
            Intent::ToggleMuted(tab),
        ),
    };
    let icon = row.face.icon(GLYPH, window, cx);
    div()
        .id(row.face.key("media-row"))
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(HEIGHT))
        .pl(px(ROW_INSET))
        .pr(px(tokens::SPACE_1))
        .rounded(px(tokens::RADIUS_CONTROL))
        .border_1()
        .border_color(colors.line_soft)
        .bg(faded(colors.hover, hovered))
        .cursor_pointer()
        .active(|row| row.bg(colors.hover_2))
        .on_hover(on_hover)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(GLYPH_BOX))
                .child(icon),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(tokens::TEXT_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.ink)
                        .child(row.title),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_3)
                        .child(row.detail),
                ),
        )
        .children(play)
        .child(mute)
        .when(!leaving, |element| {
            element.on_click(move |_, window, cx| on_intent(Intent::Activate(tab), window, cx))
        })
}
