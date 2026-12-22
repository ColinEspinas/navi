//! The favorites, as the sidebar and the tab strip show them: a tile for
//! each, its site's icon alone, the same in every space. See
//! [`browser_core::session`]'s favorites.
//!
//! A tile is fndn's outline toggle: the surface with its edge, the inset
//! under the pointer, and the fill of the active tab's row while it is the
//! tab in view. Its title is told by its tooltip, and what its page says is
//! unread stands in its top right corner. The tiles fill the
//! sidebar's width, as many to a row as are wide enough, and no more than
//! there are favorites; folded to the rail, the sidebar has one to a row.
//!
//! A tab let go over the favorites becomes one, where it is let go: on a
//! tile, it takes that tile's place. A favorite is carried from its tile to
//! another place among them, or out to the tabs of the space shown, which
//! it then joins. With no favorite yet, a place to let a tab go shows while
//! one is carried.
//!
//! The grid shows what it is given and reports what the user asks for as an
//! [`Intent`]; it changes nothing itself.

use crate::{
    context_menu,
    shell::{Intent, IntentHandler},
    tab_drag,
    tab_face::{SITE_ICON, TabFace},
};
use browser_core::TabId;
use fndn::{
    ActiveTheme as _, Count, CountSize, CountVariant, Elevated as _, Icon, IconName, Tooltip,
    elevation,
    motion::{self, Timing, mix},
    tokens,
};
use gpui::{
    AnyElement, App, BoxShadow, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px,
};

/// What the user asks about the favorites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FavoriteAsk {
    /// Make this tab a favorite, at this place among them or after them; a
    /// favorite already moves there.
    Place(TabId, Option<usize>),
    /// Make this favorite a tab of the space shown again, at this position
    /// among its tabs or after them.
    Remove(TabId, Option<usize>),
}

/// The height of a tile.
pub const TILE_HEIGHT: f32 = 36.;
/// The least width of a tile: more of them to a row would leave each too
/// narrow to point at.
const LEAST_TILE: f32 = 44.;
/// The most tiles to a row, however wide the sidebar.
const MOST_IN_ROW: usize = 8;
/// The room between tiles.
const GAP: f32 = tokens::SPACE_2;
const RADIUS: f32 = tokens::RADIUS_CONTROL;
/// How far in from the tile's top right corner its unread count is.
const UNREAD_INSET: f32 = 3.;
/// How far in from the tile's top right corner its unread dot is: as far
/// as the middle of a count would be.
const DOT_INSET: f32 = 6.;
/// What tells the favorites from the other things that take a carried tab:
/// see [`tab_drag::taking`].
const TAKER: u64 = 1 << 62;

/// How many tiles to a row of `width`, for `count` favorites: as many as
/// are wide enough, and no more than there are.
pub fn in_row(width: f32, count: usize) -> usize {
    let fit = ((width + GAP) / (LEAST_TILE + GAP)).floor().max(1.) as usize;
    fit.min(MOST_IN_ROW).min(count.max(1))
}

/// The favorites in the sidebar: `width` wide, `rail` when it is folded,
/// or on its way there.
pub fn grid(
    favorites: Vec<TabFace>,
    width: f32,
    rail: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let carrying = tab_drag::in_progress(window, cx);
    let empty = favorites.is_empty();
    // With no favorite, a place to let a tab go shows while one is carried.
    let offered = motion::follow(
        "favorites-offered",
        if empty && carrying { 1. } else { 0. },
        Timing::FAST,
        window,
        cx,
    );
    if empty && offered == 0. {
        return None;
    }
    if empty {
        return Some(offer(width, rail, offered, on_intent, cx));
    }
    let columns = if rail {
        1
    } else {
        in_row(width, favorites.len())
    };
    let tile_width = (width - GAP * (columns - 1) as f32) / columns as f32;
    let rows = favorites.chunks(columns).enumerate().map(|(row, faces)| {
        div()
            .flex()
            .gap(px(GAP))
            .children(faces.iter().enumerate().map(|(at, face)| {
                let index = row * columns + at;
                tile(
                    face,
                    index,
                    tile_width,
                    carrying,
                    on_intent.clone(),
                    window,
                    cx,
                )
            }))
    });
    let list = div()
        .id("favorites")
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(GAP))
        .children(rows);
    // Let go between the tiles, a tab goes after the favorites.
    let on_intent = on_intent.clone();
    Some(
        tab_drag::taking(
            list,
            TAKER,
            |style| style,
            move |tab, window, cx| {
                on_intent(Intent::Favorite(FavoriteAsk::Place(tab, None)), window, cx)
            },
        )
        .into_any_element(),
    )
}

/// The favorites at the start of the tab strip: a tile for each, `height`
/// high and as wide, one after the other.
pub fn strip(
    favorites: Vec<TabFace>,
    height: f32,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if favorites.is_empty() {
        return None;
    }
    let carrying = tab_drag::in_progress(window, cx);
    let tiles = favorites.iter().enumerate().map(|(index, face)| {
        tile(face, index, height, carrying, on_intent.clone(), window, cx).h(px(height))
    });
    let row = div()
        .id("favorites-strip")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(tokens::SPACE_1))
        .children(tiles);
    let on_intent = on_intent.clone();
    Some(
        tab_drag::taking(
            row,
            TAKER,
            |style| style,
            move |tab, window, cx| {
                on_intent(Intent::Favorite(FavoriteAsk::Place(tab, None)), window, cx)
            },
        )
        .into_any_element(),
    )
}

/// The edge of fndn's outline controls, with none of their shadow: a ring
/// on the element's own edge.
fn edge(cx: &App) -> Vec<BoxShadow> {
    elevation(cx.theme().shadows().btn)
        .into_iter()
        .filter(|shadow| shadow.blur_radius == px(0.) && shadow.offset == point(px(0.), px(0.)))
        .collect()
}

/// The tile of the favorite `face`, at `index` among them.
fn tile(
    face: &TabFace,
    index: usize,
    width: f32,
    carrying: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Stateful<gpui::Div> {
    let colors = cx.theme().colors();
    let id = face.id;
    let active = motion::follow(
        face.key("favorite-active"),
        if face.active { 1. } else { 0. },
        Timing::FAST,
        window,
        cx,
    );
    let (hovered, on_hover) = motion::hover(face.key("favorite-hover"), window, cx);
    let fill = mix(
        crate::material::tile(hovered, cx),
        crate::material::chosen(cx),
        active,
    );
    let title = face.title.clone();
    let hinted = !face.under_menu && !carrying;
    let under_menu = face.under_menu;
    let lit = colors.hover_2;
    let carried = {
        let face = face.clone();
        move |window: &mut Window, cx: &mut App| carried_tile(&face, width, window, cx)
    };
    let tile = div()
        .id(face.key("favorite"))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(width))
        .h(px(TILE_HEIGHT))
        .rounded(px(RADIUS))
        .cursor_pointer()
        .bg(fill)
        .child(
            div()
                .size(px(SITE_ICON))
                .child(face.icon(SITE_ICON, window, cx)),
        )
        .children(unread(face, width, cx))
        .elevated(px(RADIUS), edge(cx))
        // The sidebar clips what reaches past it: the ring is inside the
        // tile's edge.
        .when(face.keyed, |tile| {
            tile.child(crate::sidebar_keys::ring(RADIUS, cx))
        })
        // A key's command about one tab acts on the tab under the pointer.
        .child(crate::aimed_tab::mark(id))
        .active(|tile| tile.bg(lit))
        .on_hover(on_hover)
        .when(hinted, |tile| {
            tile.tooltip(move |_, cx| Tooltip::build(title.clone(), None, cx))
        })
        .on_click({
            let on_intent = on_intent.clone();
            move |_, window, cx| on_intent(Intent::Activate(id), window, cx)
        })
        .on_mouse_down(MouseButton::Middle, {
            let on_intent = on_intent.clone();
            move |_, window, cx| on_intent(Intent::Close(id), window, cx)
        })
        .map(|tile| {
            let on_intent = on_intent.clone();
            context_menu::asking(tile, under_menu, move |at, window, cx| {
                on_intent(Intent::OpenTabMenu(id, at), window, cx)
            })
        });
    let tile = tab_drag::carry(tile, id, carried);
    // A tab let go on a tile takes its place.
    tab_drag::taking(
        tile,
        TAKER + 1 + index as u64,
        move |style| style.bg(lit),
        move |tab, window, cx| {
            if tab != id {
                let ask = FavoriteAsk::Place(tab, Some(index));
                on_intent(Intent::Favorite(ask), window, cx);
            }
        },
    )
}

/// What the favorite's page says is unread, in the top right corner of its
/// tile `width` wide: fndn's boxed count, or in a tile too narrow for one
/// (the rail, the strip), and for something new with no number, the dot.
/// Faded while the favorite sleeps, as its icon is.
fn unread(face: &TabFace, width: f32, cx: &App) -> Option<AnyElement> {
    let mark = face.unread_mark()?;
    let corner = |inset: f32| {
        div()
            .absolute()
            .top(px(inset))
            .right(px(inset))
            .opacity(crate::tab_face::resting(mark.asleep))
    };
    Some(match mark.unread.badge().filter(|_| width >= LEAST_TILE) {
        Some(count) => corner(UNREAD_INSET)
            .child(
                Count::new(count)
                    .variant(CountVariant::Boxed)
                    .size(CountSize::Sm),
            )
            .into_any_element(),
        None => corner(DOT_INSET)
            .child(crate::tab_face::unread_dot(cx))
            .into_any_element(),
    })
}

/// A favorite as it is carried under the pointer: its tile, lifted.
fn carried_tile(face: &TabFace, width: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let colors = cx.theme().colors();
    let shadows = cx.theme().shadows();
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(width))
        .h(px(TILE_HEIGHT))
        .rounded(px(RADIUS))
        .bg(colors.surface)
        .elevated(px(RADIUS), elevation(shadows.raised))
        .child(
            div()
                .size(px(SITE_ICON))
                .child(face.icon(SITE_ICON, window, cx)),
        )
        .into_any_element()
}

/// Where a tab carried is let go to become the first favorite: as high as
/// a tile once `shown` whole.
fn offer(width: f32, rail: bool, shown: f32, on_intent: IntentHandler, cx: &mut App) -> AnyElement {
    let colors = cx.theme().colors();
    let lit = colors.hover_2;
    let place = div()
        .id("favorites-offer")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(tokens::SPACE_2))
        .w(px(width))
        .h(px(TILE_HEIGHT * shown))
        .overflow_hidden()
        .opacity(shown)
        .rounded(px(RADIUS))
        .text_size(px(tokens::TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.ink_3)
        .elevated(px(RADIUS), edge(cx))
        .child(
            Icon::new(IconName::Star)
                .size(px(SITE_ICON))
                .color(colors.ink_3),
        )
        .when(!rail, |place| place.child("Add to favorites"));
    tab_drag::taking(
        place,
        TAKER,
        move |style| style.bg(lit),
        move |tab, window, cx| {
            on_intent(Intent::Favorite(FavoriteAsk::Place(tab, None)), window, cx)
        },
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tiles_fill_the_row_as_many_as_are_wide_enough() {
        // The sidebar as it comes, inside its padding.
        assert_eq!(in_row(208., 10), 4);
        // No more to a row than there are favorites: two share it.
        assert_eq!(in_row(208., 2), 2);
        // The sidebar at its narrowest, and at its widest.
        assert_eq!(in_row(164., 10), 3);
        assert_eq!(in_row(464., 20), MOST_IN_ROW);
        // A rail has room for one.
        assert_eq!(in_row(36., 5), 1);
        assert_eq!(in_row(208., 0), 1);
    }
}
