//! The folders of the pinned tabs, as the sidebar lists them.
//!
//! The pinned tabs of a space are an outline (see
//! [`browser_core::OutlineRow`]): a folder's row comes before what it holds,
//! which is drawn a level further in while the folder is open. The rows
//! follow fndn's tree view at the sidebar's size: a level is 26px, the
//! caret's 20px box and the gap after it, so a tab's glyph is under its
//! folder's name; a hairline in `line-strong` runs down each level, under
//! its folder's caret. The caret turns down over `duration.move` as the
//! folder opens, and what it holds comes and goes as tabs open and close:
//! revealed, the rows taking their room. In the rail, the levels close up,
//! so every glyph stays in its middle.
//!
//! A folder's row takes a tab let go onto it, as a pinned tab's row does,
//! which makes a folder of the two: see [`crate::tab_drag`].

use crate::{
    context_menu,
    shell::{Intent, IntentHandler},
    sidebar::{Fold, ROW_GAP, ROW_HEIGHT, ROW_INSET, ROW_RADIUS, row},
    tab_drag::Row,
    tab_face::{TabFace, UnreadMark},
};
use browser_core::{FolderId, OutlinePlace, OutlineRow, TabId};
use fndn::{
    ActiveTheme as _, IconName, TextField, Tooltip, focus_ring,
    motion::{self, Present, Timing, faded},
};
use gpui::{
    AnyElement, App, ClickEvent, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Point, SharedString, StatefulInteractiveElement as _, Styled as _,
    Transformation, Window, div, percentage, prelude::FluentBuilder as _, px, svg,
};
use std::collections::{HashMap, HashSet};

/// How far in each level of the outline is: the caret's box and the gap
/// after it, as fndn's tree view has them at this size.
pub const LEVEL: f32 = 26.;
/// The caret's glyph, in the box a row's glyph is in.
const CARET: f32 = 13.;
/// Where a level's hairline stands, from the start of the level above:
/// under the middle of that level's caret.
const GUIDE_AT: f32 = ROW_INSET + 10.;

/// What the user asks of the folders of the pinned tabs, and of where a
/// pinned tab goes among them.
#[derive(Clone, Debug, PartialEq)]
pub enum FolderAsk {
    /// Open the folder, or close it.
    Toggle(FolderId),
    /// Open the folder's menu, at this place of the window.
    Menu(FolderId, Point<Pixels>),
    /// Put this tab at this place of the outline, pinning it if it is not.
    Place(TabId, OutlinePlace),
    /// Make a folder of these two pinned tabs, where the second is.
    FoldTogether(TabId, TabId),
    /// Name the folder being renamed as its field says, or leave its name
    /// as it was.
    Renamed(bool),
}

/// A folder as its row shows it.
#[derive(Clone)]
pub struct FolderFace {
    pub id: FolderId,
    pub name: SharedString,
    pub open: bool,
    pub depth: usize,
    /// How many tabs it holds, at every level.
    pub tabs: usize,
    /// The field its name is changed in, while it is.
    pub renaming: Option<Entity<TextField>>,
    /// A menu is open: the other button moves it here.
    pub under_menu: bool,
    /// Its row has the keys of the sidebar.
    pub keyed: bool,
    /// What the pages of the tabs it holds say is unread, all together.
    pub unread: Option<UnreadMark>,
}

/// A row of the sidebar's list: a tab, at a level of the outline when it is
/// pinned, or a folder.
#[derive(Clone)]
pub enum Item {
    Tab { face: TabFace, depth: usize },
    Folder(FolderFace),
}

impl Item {
    pub fn row(&self) -> Row {
        match self {
            Item::Tab { face, .. } => Row::Tab(face.id),
            Item::Folder(folder) => Row::Folder(folder.id),
        }
    }

    /// Whether the row is among the pinned ones, before the hairline.
    pub fn pinned(&self) -> bool {
        match self {
            Item::Tab { face, .. } => face.pinned,
            Item::Folder(_) => true,
        }
    }

    pub fn tab(&self) -> Option<&TabFace> {
        match self {
            Item::Tab { face, .. } => Some(face),
            Item::Folder(_) => None,
        }
    }
}

/// The folders of the pinned tabs, as the shell gives them to the sidebar.
#[derive(Clone, Default)]
pub struct Pinned {
    /// The rows of the outline, in order: see [`browser_core::Session::pinned_rows`].
    pub rows: Vec<OutlineRow>,
    /// The folder whose name is being changed, and its field.
    pub renaming: Option<(FolderId, Entity<TextField>)>,
    /// The folder whose row has the keys of the sidebar.
    pub keyed: Option<FolderId>,
    /// What the pages of the tabs each folder holds say is unread.
    pub unread: HashMap<FolderId, UnreadMark>,
}

/// The rows of the sidebar, in order: the pinned ones as the outline has
/// them, a tab that a closed folder holds left out, then the others. Without
/// an outline, the pinned tabs are at its top.
pub fn items(tabs: Vec<TabFace>, pinned: Option<&Pinned>, under_menu: bool) -> Vec<Item> {
    let Some(pinned) = pinned.filter(|pinned| !pinned.rows.is_empty()) else {
        return tabs
            .into_iter()
            .map(|face| Item::Tab { face, depth: 0 })
            .collect();
    };
    let (mut pinned_faces, others): (HashMap<TabId, TabFace>, Vec<TabFace>) = {
        let (pinned_faces, others): (Vec<TabFace>, Vec<TabFace>) =
            tabs.into_iter().partition(|face| face.pinned);
        (
            pinned_faces
                .into_iter()
                .map(|face| (face.id, face))
                .collect(),
            others,
        )
    };
    let mut items = Vec::with_capacity(pinned.rows.len() + others.len());
    for row in &pinned.rows {
        match row {
            OutlineRow::Tab { id, depth } => {
                if let Some(face) = pinned_faces.remove(id) {
                    items.push(Item::Tab {
                        face,
                        depth: *depth,
                    });
                }
            }
            OutlineRow::Folder {
                folder,
                depth,
                tabs,
            } => items.push(Item::Folder(FolderFace {
                id: folder.id(),
                name: folder.name().to_string().into(),
                open: folder.is_open(),
                depth: *depth,
                tabs: *tabs,
                renaming: pinned
                    .renaming
                    .as_ref()
                    .filter(|(renamed, _)| *renamed == folder.id())
                    .map(|(_, field)| field.clone()),
                under_menu,
                keyed: pinned.keyed == Some(folder.id()),
                unread: pinned.unread.get(&folder.id()).copied(),
            })),
        }
    }
    items.extend(others.into_iter().map(|face| Item::Tab { face, depth: 0 }));
    items
}

/// What a tab let go among the rows asks for. `items` are the rows as they
/// were drawn before it was taken, and `pinned_tabs` how many tabs of the
/// space are pinned, those a closed folder holds too.
pub fn landed(items: &[Row], rows: &[OutlineRow], pinned_tabs: usize) -> crate::tab_drag::Place {
    let items = items.to_vec();
    let rows = rows.to_vec();
    // What a tab let go at the position `to` among the rows asks for.
    let moved = move |tab: TabId, to: usize, items: &[Row], rows: &[OutlineRow]| {
        let from = items.iter().position(|row| *row == Row::Tab(tab))?;
        if from < rows.len() {
            // Among the pinned rows: after the row above where it was let
            // go.
            let others: Vec<OutlineRow> = rows
                .iter()
                .filter(|row| !matches!(row, OutlineRow::Tab { id, .. } if *id == tab))
                .cloned()
                .collect();
            let place = browser_core::place_between(&others, to);
            Some(Intent::Folder(FolderAsk::Place(tab, place)))
        } else {
            // Among the others, which follow every pinned tab.
            Some(Intent::MoveTab(tab, to - rows.len() + pinned_tabs))
        }
    };
    std::rc::Rc::new(move |landed| {
        use crate::tab_drag::Landed;
        match landed {
            Landed::IntoSplit { tab, beside, after } => {
                Some(Intent::SplitBeside(tab, beside, after))
            }
            Landed::OutOfSplit { tab, to } => Some(Intent::OutOfSplit(
                tab,
                moved(tab, to, &items, &rows).map(Box::new),
            )),
            Landed::Moved { tab, to } => moved(tab, to, &items, &rows),
            Landed::Clicked(tab) => Some(Intent::Activate(tab)),
            Landed::Onto { tab, row } => match items.get(row)? {
                Row::Folder(folder) => Some(Intent::Folder(FolderAsk::Place(
                    tab,
                    OutlinePlace {
                        folder: Some(*folder),
                        index: usize::MAX,
                    },
                ))),
                Row::Tab(onto) if *onto != tab => {
                    Some(Intent::Folder(FolderAsk::FoldTogether(tab, *onto)))
                }
                Row::Tab(_) => None,
            },
        }
    })
}

/// How far in a row at `depth` starts, as far as the sidebar is open.
pub fn indent(depth: usize, fold: Fold) -> f32 {
    LEVEL * depth as f32 * fold.openness()
}

/// The hairlines down the levels a row at `depth` is in, each under the
/// caret of the folder that level is in, over the gap under the row too, so
/// that each level is one line.
pub fn guides(depth: usize, fold: Fold, cx: &App) -> impl Iterator<Item = AnyElement> {
    let color = faded(cx.theme().colors().line_strong, fold.copy());
    let openness = fold.openness();
    (0..depth).map(move |level| {
        div()
            .absolute()
            .top_0()
            .h(px(ROW_HEIGHT + ROW_GAP))
            .left(px(GUIDE_AT + LEVEL * level as f32 * openness))
            .w(px(0.))
            .border_l_1()
            .border_color(color)
            .into_any_element()
    })
}

/// A folder's row: its caret, which turns down while it is open, and its
/// name, or the field that changes it. A click opens or closes it.
pub fn folder_row(
    folder: Present<FolderFace>,
    fold: Fold,
    onto: bool,
    // Nothing tells a name while a tab is carried.
    carrying: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let Present {
        item: folder,
        leaving,
        ..
    } = folder;
    let id = folder.id;
    let key = |part: &'static str| gpui::ElementId::NamedInteger(part.into(), id.as_u64());
    let turn = motion::follow(
        key("folder-turn"),
        if folder.open { 1. } else { 0. },
        Timing::MOVE,
        window,
        cx,
    );
    // The row a carried tab would be let go onto takes the fill of the
    // place it would land at.
    let onto = motion::follow(
        key("folder-onto"),
        if onto { 1. } else { 0. },
        Timing::FAST,
        window,
        cx,
    );
    let caret = svg()
        .path(IconName::CaretRight.path())
        .flex_none()
        .size(px(CARET))
        .text_color(colors.ink_3)
        .with_transformation(Transformation::rotate(percentage(turn * 0.25)));
    let name = folder.name.clone();
    let renaming = folder.renaming.clone().filter(|_| fold.copy() > 0.);
    // Renamed, the row's text is the field that changes it.
    let text = if renaming.is_some() {
        SharedString::default()
    } else {
        name.clone()
    };
    let row = row(key("folder"), caret, text, fold)
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.ink_2)
        .bg(faded(colors.hover_2, onto))
        .active(|row| row.bg(colors.hover_2))
        .when(folder.keyed && renaming.is_none(), |row| {
            row.child(crate::sidebar_keys::ring(ROW_RADIUS, cx))
        })
        // Closed, it says what its tabs have unread, as a live folder does;
        // open, its tabs say it.
        .children(
            folder
                .unread
                .filter(|_| !folder.open && renaming.is_none() && fold.copy() > 0.)
                .map(|mark| {
                    div()
                        .opacity(fold.copy())
                        .child(crate::tab_face::unread_end(mark, cx))
                }),
        );
    let row = match renaming {
        // The row is then a field the keys are in: the surface and the
        // accent ring, the name where it was. Enter keeps the name, Escape
        // leaves it as it was, and so does a press anywhere else.
        Some(field) => {
            let ask = on_intent.clone();
            let away = on_intent.clone();
            row.bg(colors.surface)
                .shadow(focus_ring(colors.accent, colors.accent_tint))
                .cursor_text()
                .on_key_down(
                    move |event, window, cx| match event.keystroke.key.as_str() {
                        "enter" => {
                            cx.stop_propagation();
                            ask(Intent::Folder(FolderAsk::Renamed(true)), window, cx)
                        }
                        "escape" => {
                            cx.stop_propagation();
                            ask(Intent::Folder(FolderAsk::Renamed(false)), window, cx)
                        }
                        _ => {}
                    },
                )
                .on_mouse_down_out(move |_, window, cx| {
                    away(Intent::Folder(FolderAsk::Renamed(true)), window, cx)
                })
                .child(renaming_field(field, fold))
        }
        None => row.when(!leaving, |row| {
            let toggle = {
                let on_intent = on_intent.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on_intent(Intent::Folder(FolderAsk::Toggle(id)), window, cx)
                }
            };
            let told = match folder.tabs {
                1 => format!("{name} · 1 tab"),
                tabs => format!("{name} · {tabs} tabs"),
            };
            let under_menu = folder.under_menu;
            row.when(!under_menu && !carrying, |row| {
                row.tooltip(move |_, cx| Tooltip::build(told.clone(), None, cx))
            })
            .on_click(toggle)
            .map(|row| {
                context_menu::asking(row, under_menu, move |at, window, cx| {
                    on_intent(Intent::Folder(FolderAsk::Menu(id, at)), window, cx)
                })
            })
        }),
    };
    div()
        .relative()
        .pl(px(indent(folder.depth, fold)))
        .children(guides(folder.depth, fold, cx))
        .child(row)
        .into_any_element()
}

/// The field a folder's name is changed in, where its name was. The row's
/// own text is not drawn: the field takes its place.
fn renaming_field(field: Entity<TextField>, fold: Fold) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .opacity(fold.copy())
        .child(field)
        .into_any_element()
}

/// The tabs that are listed, of `tabs`: all but the pinned ones a closed
/// folder holds.
pub fn listed(tabs: &[TabFace], pinned: &Pinned) -> Vec<TabFace> {
    if pinned.rows.is_empty() {
        return tabs.to_vec();
    }
    let shown: HashSet<TabId> = pinned
        .rows
        .iter()
        .filter_map(|row| match row {
            OutlineRow::Tab { id, .. } => Some(*id),
            OutlineRow::Folder { .. } => None,
        })
        .collect();
    tabs.iter()
        .filter(|tab| !tab.pinned || shown.contains(&tab.id))
        .cloned()
        .collect()
}
