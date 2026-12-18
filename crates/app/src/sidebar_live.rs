//! The live folders of the space shown, as the sidebar lists them.
//!
//! They stand over the pinned tabs, under the favorites, in a list of their
//! own: a live folder holds no tab, so no tab is dragged among its rows.
//! A folder's row is a folder's (see [`crate::sidebar_folders`]): its
//! caret turns as it opens, and what it holds comes and goes. Each item of
//! its feed is a row that looks like a tab asleep: the site's icon, faded,
//! and the item's title, with a dot at its end while it is unread. A closed
//! folder with unread items has the dot too. A feed that could not be read
//! puts a warning at the end of its folder's row, which says why under the
//! pointer; one being fetched, a spinner.

use crate::{
    context_menu,
    shell::{Intent, IntentHandler},
    sidebar::{Fold, GLYPH, ROW_GAP, ROW_HEIGHT, ROW_RADIUS, row},
    sidebar_folders::{guides, indent},
    site_icons,
};
use browser_core::session::live_folders::LiveFolderId;
use fndn::{
    ActiveTheme as _, GlideList, Icon, IconName, Spinner, Tooltip,
    motion::{self, Present, Timing},
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Image, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, Point, SharedString,
    StatefulInteractiveElement as _, Styled as _, Transformation, Window, div, percentage,
    prelude::FluentBuilder as _, px, svg,
};
use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::Arc,
};

/// The caret's glyph, as a folder's row has it.
const CARET: f32 = 13.;
/// The box at the end of a row the dot, the warning or the spinner is in:
/// as wide as a tab's close button, so the titles end on one line.
const END: f32 = crate::tab_face::UNREAD_END;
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

/// What stays the same of a row as it comes and goes.
#[derive(Clone, PartialEq)]
enum RowKey {
    Folder(LiveFolderId),
    Item(LiveFolderId, String),
}

/// A number of the item `item` of `folder`, for the ids of its parts.
fn item_number(folder: LiveFolderId, item: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    folder.as_u64().hash(&mut hasher);
    item.hash(&mut hasher);
    hasher.finish()
}

/// The live folders' list, or nothing while the space has none.
pub fn list(
    folders: Vec<LiveFace>,
    fold: Fold,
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
    let rows = motion::presence("live-present", rows, Timing::REVEAL, window, cx);
    let mut list = GlideList::new("live-list", px(ROW_HEIGHT))
        .gap(px(ROW_GAP))
        .radius(px(ROW_RADIUS))
        .max_height(px((ROW_HEIGHT + ROW_GAP) * MOST_ROWS));
    for row in rows {
        let Present {
            item,
            presence,
            leaving,
        } = row;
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
        list = list.row_present(key, element, presence);
    }
    Some(div().flex_none().child(list).into_any_element())
}

/// What stands at the end of a folder's row: a spinner while its feed is
/// fetched, a warning when it could not be read, the dot while it is closed
/// with unread items.
fn folder_end(folder: &LiveFace, cx: &App) -> Option<AnyElement> {
    let colors = cx.theme().colors();
    let end = || {
        div()
            .id(ElementId::NamedInteger(
                "live-folder-end".into(),
                folder.id.as_u64(),
            ))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(END))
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
                        .size(px(14.))
                        .color(colors.orange),
                )
                .when(!folder.under_menu, |end| {
                    end.tooltip(move |_, cx| Tooltip::build(told.clone(), None, cx))
                })
                .into_any_element(),
        );
    }
    (!folder.open && folder.unread > 0).then(|| end().child(dot(cx)).into_any_element())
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
    let turn = motion::follow(
        key("live-folder-turn"),
        if folder.open { 1. } else { 0. },
        Timing::MOVE,
        window,
        cx,
    );
    let caret = svg()
        .path(IconName::CaretRight.path())
        .flex_none()
        .size(px(CARET))
        .text_color(colors.ink_3)
        .with_transformation(Transformation::rotate(percentage(turn * 0.25)));
    let end = folder_end(&folder, cx).filter(|_| fold.copy() > 0.);
    let told = match folder.unread {
        0 => format!("{} · live folder", folder.name),
        1 => format!("{} · 1 unread", folder.name),
        unread => format!("{} · {unread} unread", folder.name),
    };
    let under_menu = folder.under_menu;
    row(key("live-folder"), caret, folder.name.clone(), fold)
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.ink_2)
        .active(|row| row.bg(colors.hover_2))
        .when(folder.keyed, |row| {
            row.child(crate::sidebar_keys::ring(ROW_RADIUS, cx))
        })
        .children(end.map(|end| div().flex_none().opacity(fold.copy()).child(end)))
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
    let row = row(key("live-item"), icon, item.title.clone(), fold)
        .font_weight(FontWeight::MEDIUM)
        // Read, the row is as quiet as a tab asleep; unread, it reads as
        // one that has something new.
        .text_color(if unread { colors.ink } else { colors.ink_2 })
        .active(|row| row.bg(colors.hover_2))
        .when(item.keyed, |row| {
            row.child(crate::sidebar_keys::ring(ROW_RADIUS, cx))
        })
        .when(fold.copy() > 0. && unread, |row| {
            row.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(END))
                    .opacity(fold.copy())
                    .child(dot(cx)),
            )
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
    div()
        .relative()
        .pl(px(indent(1, fold)))
        .children(guides(1, fold, cx))
        .child(row)
        .into_any_element()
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
