//! The live folders of the space shown, as the sidebar lists them.
//!
//! They stand over the pinned tabs, under the favorites, in a list of their
//! own: a live folder holds no tab, so no tab is dragged among its rows.
//! A folder's row is a folder's (see [`crate::sidebar_folders`]): its
//! glyph opens as it does, and what it holds comes and goes. Each item of
//! its feed is a row that looks like a tab asleep: the site's icon, faded,
//! and the item's title, with a dot at its end while it is unread. A closed
//! folder with unread items has the dot too. A feed that could not be read
//! puts a warning at the end of its folder's row, which says why under the
//! pointer; one being fetched, a spinner. As the other folders, one is shown
//! as a card, itself and its items, under the pointer and in the rail.

use crate::{
    context_menu, row_end,
    shell::{Intent, IntentHandler},
    sidebar::{
        Fold, GLIDE, GLYPH, ROW_GAP, ROW_HEIGHT, ROW_RADIUS, indented, row_fill, row_on, row_ring,
    },
    sidebar_folders::{CARD_EDGE, card_ends, caret_end, folder_card, heading, indent},
    site_icons,
};
use browser_core::{session::live_folders::LiveFolderId, unread::Unread};
use fndn::{
    ActiveTheme as _, GlideList, Icon, IconName, Spinner, Tooltip,
    motion::{self, Present, Timing, faded},
    tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Image, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, Point, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::Arc,
};

/// A site's icon on an item's row, faded as a tab's is while it sleeps.
const ASLEEP: f32 = 0.5;
/// The most room the live folders take: past it, their list scrolls, and
/// the tabs keep the rest.
const MOST_ROWS: f32 = 12.5;

/// What the user asks of the live folders.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveAsk {
    /// Open the folder, or close it.
    Toggle(LiveFolderId),
    /// Open the folder's menu, at this place of the window.
    Menu(LiveFolderId, Point<Pixels>),
    /// Open this item of the folder in a tab, and mark it read. In the
    /// background when `false`: the tab opens without being gone to.
    Open {
        folder: LiveFolderId,
        item: String,
        go: bool,
    },
}

/// What the menu of a live folder does to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveAction {
    MarkRead,
    Refresh,
    Edit,
    Delete,
}

/// A live folder as its rows show it.
#[derive(Clone)]
pub struct LiveFace {
    pub id: LiveFolderId,
    pub name: SharedString,
    pub open: bool,
    pub unread: usize,
    /// Why its feed could not be read, the last time.
    pub failure: Option<SharedString>,
    /// Its feed is being fetched.
    pub refreshing: bool,
    /// A menu is open: no title is told, and the other button moves it.
    pub under_menu: bool,
    /// Its row has the keys of the sidebar.
    pub keyed: bool,
    pub items: Vec<LiveItemFace>,
}

/// An item of a live folder as its row shows it.
#[derive(Clone)]
pub struct LiveItemFace {
    pub id: String,
    pub title: SharedString,
    pub icon: Option<Arc<Image>>,
    pub unread: bool,
    /// Its row has the keys of the sidebar.
    pub keyed: bool,
}

/// A row of the list: a folder, or an item in it.
#[derive(Clone)]
enum LiveRow {
    Folder(LiveFace),
    Item(LiveFolderId, LiveItemFace, bool),
}

impl LiveRow {
    fn key(&self) -> RowKey {
        match self {
            LiveRow::Folder(folder) => RowKey::Folder(folder.id),
            LiveRow::Item(folder, item, _) => RowKey::Item(*folder, item.id.clone()),
        }
    }
}

/// What stays the same of a row as it comes and goes.
#[derive(Clone, PartialEq)]
enum RowKey {
    Folder(LiveFolderId),
    Item(LiveFolderId, String),
}

impl RowKey {
    fn folder(&self) -> LiveFolderId {
        match self {
            RowKey::Folder(folder) | RowKey::Item(folder, _) => *folder,
        }
    }
}

/// What the list keeps from one frame to the next.
#[derive(Default)]
struct Kept {
    /// The row the pointer is on.
    pointed: Option<RowKey>,
}

/// A number of the item `item` of `folder`, for the ids of its parts.
fn item_number(folder: LiveFolderId, item: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    folder.as_u64().hash(&mut hasher);
    item.hash(&mut hasher);
    hasher.finish()
}

/// The live folders' list, or nothing while the space has none. The folder
/// under the pointer is shown as a card, if the pointer `hovers`: not while
/// it carries something. Pinned rows that follow, if it stands
/// `before_pinned` ones, follow as its own rows do; before other tabs it
/// stands apart, as the pinned rows would.
pub fn list(
    folders: Vec<LiveFace>,
    fold: Fold,
    hovers: bool,
    before_pinned: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if folders.is_empty() {
        return None;
    }
    let mut rows: Vec<(RowKey, LiveRow)> = Vec::new();
    for folder in folders {
        let (id, open) = (folder.id, folder.open);
        let under_menu = folder.under_menu;
        let items = folder.items.clone();
        rows.push((RowKey::Folder(id), LiveRow::Folder(folder)));
        if open {
            rows.extend(items.into_iter().map(|item| {
                (
                    RowKey::Item(id, item.id.clone()),
                    LiveRow::Item(id, item, under_menu),
                )
            }));
        }
    }
    // A folder opens or closes as one wipe through what it holds.
    let mut rows = motion::presence("live-present", rows, Timing::REVEAL, window, cx);
    motion::as_one(&mut rows);
    let mut list = GlideList::new("live-list", px(ROW_HEIGHT))
        .joined(GLIDE)
        .gap(px(ROW_GAP))
        .radius(px(ROW_RADIUS));

    let kept = window.use_keyed_state("live-kept", cx, |_, _| Kept::default());
    let pointed = kept
        .read(cx)
        .pointed
        .as_ref()
        .filter(|key| hovers && rows.iter().any(|row| row.item.key() == **key))
        .map(RowKey::folder);
    // Where each row starts and ends: one that comes or goes takes its
    // share of a row, and of the gap after it.
    let mut end = 0.;
    let places: Vec<(f32, f32)> = rows
        .iter()
        .map(|row| {
            let top = end;
            end += (ROW_HEIGHT + ROW_GAP) * row.presence;
            (top, top + ROW_HEIGHT * row.presence)
        })
        .collect();
    // The cards behind the rows, as those of the other folders.
    let behind: Vec<AnyElement> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| matches!(row.item, LiveRow::Folder(_)))
        .filter_map(|(first, row)| {
            let id = row.item.key().folder();
            let held = rows[first..]
                .iter()
                .take_while(|row| row.item.key().folder() == id)
                .count();
            let hovered = held > 1 && pointed == Some(id);
            let shown = motion::follow(
                ElementId::NamedInteger("live-card-shown".into(), id.as_u64()),
                if hovered { 1. } else { 0. },
                Timing::BASE,
                window,
                cx,
            ) * fold.copy();
            let (top, bottom) = (places[first].0, places[first + held - 1].1);
            let inset = fold.inset();
            folder_card(shown.max(1. - fold.copy()), top + inset, bottom - inset, cx)
        })
        .collect();

    // The rows at the ends of the cards.
    let card_ends: Vec<[f32; 2]> = rows
        .chunk_by(|a, b| a.item.key().folder() == b.item.key().folder())
        .flat_map(|held| {
            let shares: Vec<f32> = held.iter().map(|row| row.presence).collect();
            card_ends(&shares)
        })
        .collect();
    for (row, ends) in rows.into_iter().zip(card_ends) {
        let fold = fold.in_card(ends);
        let Present {
            item,
            presence,
            leaving,
        } = row;
        let row_key = item.key();
        let (key, element) = match item {
            LiveRow::Folder(folder) => (
                ElementId::NamedInteger("live-folder-slot".into(), folder.id.as_u64()),
                folder_row(folder, fold, leaving, on_intent.clone(), window, cx),
            ),
            LiveRow::Item(folder, item, under_menu) => (
                ElementId::NamedInteger("live-item-slot".into(), item_number(folder, &item.id)),
                item_row(
                    folder,
                    item,
                    under_menu,
                    fold,
                    leaving,
                    on_intent.clone(),
                    cx,
                ),
            ),
        };
        let kept = kept.clone();
        let element = div()
            .id("live-zone")
            .h_full()
            .on_hover(move |hovered, _, cx| {
                kept.update(cx, |kept, cx| {
                    if *hovered {
                        kept.pointed = Some(row_key.clone());
                    } else if kept.pointed.as_ref() == Some(&row_key) {
                        kept.pointed = None;
                    }
                    cx.notify();
                });
            })
            .child(element);
        list = list
            .row_present(key, element, presence)
            .highlight_within(fold.fill_insets().map(px));
    }
    let apart = motion::follow(
        "live-apart",
        if before_pinned { 0. } else { 1. },
        Timing::MOVE,
        window,
        cx,
    );
    // The sidebar's parts are this far from each other: what is not left
    // between the two lists is taken back.
    let under = (tokens::SPACE_2 - CARD_EDGE) * apart;
    let back = tokens::SPACE_2 * (1. - apart);
    let most = (ROW_HEIGHT + ROW_GAP) * MOST_ROWS;
    Some(
        div()
            .id("live-folders")
            .flex_none()
            // It clips the rows, and leaves its room to a card's edge.
            // Under them it reaches to what clips the tabs, for the
            // highlight that glides from one to the other.
            .m(px(-CARD_EDGE))
            .p(px(CARD_EDGE))
            .mb(px(-under - back))
            .pb(px(under))
            .max_h(px(most + CARD_EDGE + under))
            .overflow_y_scroll()
            .child(div().relative().children(behind).child(list))
            .into_any_element(),
    )
}

/// What stands at the end of a folder's row: a spinner while its feed is
/// fetched, a warning when it could not be read, the count of its unread
/// items while it is closed.
fn folder_end(folder: &LiveFace, cx: &App) -> Option<AnyElement> {
    let colors = cx.theme().colors();
    let end = || {
        row_end::boxed().id(ElementId::NamedInteger(
            "live-folder-end".into(),
            folder.id.as_u64(),
        ))
    };
    if folder.refreshing {
        return Some(
            end()
                .child(
                    Spinner::new(ElementId::NamedInteger(
                        "live-folder-spinner".into(),
                        folder.id.as_u64(),
                    ))
                    .size(px(12.)),
                )
                .into_any_element(),
        );
    }
    if let Some(failure) = folder.failure.clone() {
        let told = SharedString::from(format!("Couldn't refresh: {failure}"));
        return Some(
            end()
                .child(
                    Icon::new(IconName::WarningCircle)
                        .size(px(row_end::GLYPH))
                        .color(colors.orange),
                )
                .when(!folder.under_menu, |end| {
                    end.tooltip(move |_, cx| Tooltip::build(told.clone(), None, cx))
                })
                .into_any_element(),
        );
    }
    (!folder.open && folder.unread > 0).then(|| {
        let count = u32::try_from(folder.unread).unwrap_or(u32::MAX);
        crate::tab_face::unread_end(Unread::count(count), cx).into_any_element()
    })
}

/// The unread dot, the one of a pinned tab whose page tells of something
/// new.
fn dot(cx: &App) -> impl IntoElement {
    crate::tab_face::unread_dot(cx)
}

fn folder_row(
    folder: LiveFace,
    fold: Fold,
    leaving: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let id = folder.id;
    let key = |part: &'static str| ElementId::NamedInteger(part.into(), id.as_u64());
    // Not a folder's glyph: what it lists comes by itself, from a feed.
    let glyph = Icon::new(IconName::Rss).size(px(GLYPH)).color(colors.ink_2);
    let turn = motion::follow(
        key("live-folder-turn"),
        if folder.open { 1. } else { 0. },
        Timing::MOVE,
        window,
        cx,
    );
    let end = folder_end(&folder, cx).filter(|_| fold.copy() > 0.);
    let told = match folder.unread {
        0 => format!("{} · live folder", folder.name),
        1 => format!("{} · 1 unread", folder.name),
        unread => format!("{} · {unread} unread", folder.name),
    };
    let under_menu = folder.under_menu;
    let dot = (folder.unread > 0)
        .then(|| crate::tab_face::corner_dot((1. - fold.copy()) * (1. - turn), cx))
        .flatten();
    let glyph = div().relative().size(px(GLYPH)).child(glyph).children(dot);
    let fill = row_fill(faded(colors.hover, 0.), Some(colors.hover_2), None, fold);
    row_end::ending(row_on(
        key("live-folder"),
        Some(fill),
        glyph,
        SharedString::default(),
        fold,
    ))
    .child(heading(folder.name.clone(), fold, cx))
    .when(folder.keyed, |row| row.child(row_ring(fold, cx)))
    .children(end.map(|end| div().flex_none().opacity(fold.copy()).child(end)))
    .child(caret_end(turn, fold, cx))
    .when(!leaving, |row| {
        let toggle = {
            let on_intent = on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Live(LiveAsk::Toggle(id)), window, cx)
            }
        };
        row.when(!under_menu, |row| {
            row.tooltip(move |_, cx| Tooltip::build(told.clone(), None, cx))
        })
        .on_click(toggle)
        .map(|row| {
            context_menu::asking(row, under_menu, move |at, window, cx| {
                on_intent(Intent::Live(LiveAsk::Menu(id, at)), window, cx)
            })
        })
    })
    .into_any_element()
}

fn item_row(
    folder: LiveFolderId,
    item: LiveItemFace,
    under_menu: bool,
    fold: Fold,
    leaving: bool,
    on_intent: IntentHandler,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let number = item_number(folder, &item.id);
    let key = |part: &'static str| ElementId::NamedInteger(part.into(), number);
    let icon = site_icons::mark(item.icon.clone(), GLYPH, cx);
    let icon = div().opacity(ASLEEP).child(icon);
    let title = item.title.clone();
    let unread = item.unread;
    let fill = row_fill(faded(colors.hover, 0.), Some(colors.hover_2), None, fold);
    let row = row_on(key("live-item"), Some(fill), icon, item.title.clone(), fold)
        .when(unread, row_end::ending)
        .font_weight(FontWeight::MEDIUM)
        // Read, the row is as quiet as a tab asleep; unread, it reads as
        // one that has something new.
        .text_color(if unread { colors.ink } else { colors.ink_2 })
        .when(item.keyed, |row| row.child(row_ring(fold, cx)))
        .when(fold.copy() > 0. && unread, |row| {
            row.child(row_end::boxed().opacity(fold.copy()).child(dot(cx)))
        })
        .when(!leaving, |row| {
            let open = |go: bool| {
                let on_intent = on_intent.clone();
                let item = item.id.clone();
                move |window: &mut Window, cx: &mut App| {
                    on_intent(
                        Intent::Live(LiveAsk::Open {
                            folder,
                            item: item.clone(),
                            go,
                        }),
                        window,
                        cx,
                    )
                }
            };
            let click = open(true);
            let middle = open(false);
            row.when(!under_menu, |row| {
                row.tooltip(move |_, cx| Tooltip::build(title.clone(), None, cx))
            })
            .on_click(move |_, window, cx| click(window, cx))
            .on_mouse_down(MouseButton::Middle, move |_, window, cx| middle(window, cx))
        });
    // An item is a level into its folder, as a pinned tab in a folder is.
    indented(row, indent(1., fold)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_of_two_folders_have_ids_of_their_own() {
        let (a, b) = (folder(1), folder(2));
        assert_ne!(item_number(a, "x"), item_number(b, "x"));
        assert_ne!(item_number(a, "x"), item_number(a, "y"));
        assert_eq!(item_number(a, "x"), item_number(a, "x"));
    }

    fn folder(number: u64) -> LiveFolderId {
        let mut session = browser_core::Session::new();
        let mut id = None;
        for _ in 0..number {
            id = session.add_live_folder(
                "https://a.example/feed",
                browser_core::session::live_folders::Refreshed::Unchanged,
                0,
            );
        }
        id.expect("a live folder")
    }
}
