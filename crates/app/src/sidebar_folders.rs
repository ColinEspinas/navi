//! The folders of the pinned tabs, as the sidebar lists them.
//!
//! The pinned tabs of a space are an outline (see
//! [`browser_core::OutlineRow`]): a folder's row comes before what it holds,
//! which is drawn a level further in while the folder is open. The rows
//! follow the sidebars of Arc and Ardia: a folder's row is a heading, its
//! glyph a folder, closed or open, the one fading into the other over
//! `duration.base`, then its name in the first ink, and at the row's end,
//! where a pinned tab's pin stands, a caret as large as the pin that turns
//! down as it opens. What it holds stands a level, 16px,
//! further in, with no line down it. What it holds comes and goes as one wipe
//! through its rows ([`fndn::motion::as_one`]), each uncovered where it
//! stays. A row that changes folder or depth travels to its place and its
//! level, and the rows around it make room: see [`places`] and
//! [`regrouped`]. In the rail, the levels close up, so every glyph stays in
//! its middle.
//!
//! A folder's row takes a tab let go onto it, as a pinned tab's row does,
//! which makes a folder of the two: see [`crate::tab_drag`]. While a tab is
//! carried over the middle of a tab's row, that row is washed with the
//! accent, edged with it, and says what letting go there does; over a
//! folder's, the whole folder is washed, its row and what it holds, as one
//! card ([`onto_wash`]).
//!
//! The other tabs have an outline too, whose folders are their groups
//! (see [`browser_core::session::groups`]): a group's row is a folder's,
//! drawn alike. Either can have a mark the user gives it, as a space has:
//! an icon for its glyph and a colour that tints the glyph. A tab let go
//! onto another of them makes a group of the two, or joins its group.

use crate::{
    context_menu, row_end,
    shell::{Intent, IntentHandler},
    sidebar::{Fold, GLYPH, ROW_RADIUS, indented, row, row_fill, row_on, row_ring},
    tab_drag::{Row, TabDrag},
    tab_face::TabFace,
};
use browser_core::{
    FolderId, NEW_FOLDER, NEW_GROUP, OutlinePlace, OutlineRow, SpaceColor, SpaceIcon, TabId,
    unread::Unread,
};
use fndn::{
    ActiveTheme as _, Icon, IconName, TextField, Tooltip,
    motion::{self, Present, Timing, faded},
    tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Point, SharedString, StatefulInteractiveElement as _, Styled as _,
    Transformation, Window, div, percentage, prelude::FluentBuilder as _, px, svg,
};
use std::collections::{HashMap, HashSet};

/// How far in each level of the outline is: fndn's `space-4`, the step
/// the sidebars of Arc and Ardia take. No line runs down a level: its rows
/// stand in by as much.
pub const LEVEL: f32 = tokens::SPACE_4;

/// What the user asks of the folders and the groups, and of where a tab
/// goes among them.
#[derive(Clone, Debug, PartialEq)]
pub enum FolderAsk {
    /// Open the folder or the group, or close it.
    Toggle(FolderId),
    /// Open the card that names it and gives it its mark: its glyph was
    /// clicked.
    Edit(FolderId),
    /// Open the menu of the folder or the group, at this place of the
    /// window.
    Menu(FolderId, Point<Pixels>),
    /// Put this tab at this place of the outline of the pinned tabs,
    /// pinning it if it is not.
    Place(TabId, OutlinePlace),
    /// Put this tab at this place of the outline of the other tabs,
    /// unpinning it if it is pinned.
    PlaceUnpinned(TabId, OutlinePlace),
    /// Put this folder, with what it holds, at this place of the outline of
    /// the pinned tabs, or this group at this one of the others'.
    PlaceFolder(FolderId, OutlinePlace),
    /// Pin this group: a folder, at this place of the outline of the pinned
    /// tabs.
    PinGroup(FolderId, OutlinePlace),
    /// Unpin this folder: a group, at this place of the outline of the
    /// others.
    UnpinFolder(FolderId, OutlinePlace),
    /// Make a folder of these two tabs, when the second is pinned, or a
    /// group when it is not, where the second is; or put the first in the
    /// group of the second.
    FoldTogether(TabId, TabId),
    /// Name the folder being renamed as its field says, or leave its name
    /// as it was.
    Renamed(bool),
    /// Tab, or Shift-Tab when true, went from the name being changed into
    /// the folder's card, which is open.
    ToCard(bool),
}

/// A folder, or a group, as its row shows it.
#[derive(Clone)]
pub struct FolderFace {
    pub id: FolderId,
    pub name: SharedString,
    pub open: bool,
    /// A folder of the pinned tabs, and not a group of the others.
    pub pinned: bool,
    /// The mark the user gave it, if any: an icon for its glyph, and a
    /// colour that tints the glyph.
    pub icon: Option<SpaceIcon>,
    pub color: Option<SpaceColor>,
    pub depth: usize,
    /// How many tabs it holds, at every level.
    pub tabs: usize,
    /// The field its name is changed in, while it is.
    pub renaming: Option<Entity<TextField>>,
    /// A menu is open: the other button moves it here.
    pub under_menu: bool,
    /// Its row has the keys of the sidebar.
    pub keyed: bool,
    /// Its card is open, under its glyph.
    pub editing: bool,
    /// What the pages of the tabs it holds say is unread, all together.
    pub unread: Option<Unread>,
}

/// A row of the sidebar's list: a tab, at a level of the outline of its
/// kind, or a folder or a group.
#[derive(Clone)]
pub enum Item {
    Tab {
        face: TabFace,
        depth: usize,
    },
    Folder(FolderFace),
    /// The heading of the folder or the group a carried tab would make,
    /// shown before it is made: see [`preview`].
    Ghost {
        depth: usize,
        pinned: bool,
    },
}

/// The key the heading a carried tab would make is drawn under: no folder
/// has it.
pub fn ghost_id() -> FolderId {
    FolderId::from_u64(u64::MAX)
}

impl Item {
    pub fn row(&self) -> Row {
        match self {
            Item::Tab { face, .. } => Row::Tab(face.id),
            Item::Folder(folder) => Row::Folder(folder.id),
            Item::Ghost { .. } => Row::Folder(ghost_id()),
        }
    }

    /// Whether the row is among the pinned ones, before the hairline.
    pub fn pinned(&self) -> bool {
        match self {
            Item::Tab { face, .. } => face.pinned,
            Item::Folder(folder) => folder.pinned,
            Item::Ghost { pinned, .. } => *pinned,
        }
    }

    /// Has the row drawn with those of the other kind, the pinned ones or
    /// the others: it is carried there, and would be one of them.
    pub fn cross(&mut self) {
        let pinned = match self {
            Item::Tab { face, .. } => &mut face.pinned,
            Item::Folder(folder) => &mut folder.pinned,
            Item::Ghost { pinned, .. } => pinned,
        };
        *pinned = !*pinned;
    }

    /// How deep in its outline the row is drawn.
    pub fn depth(&self) -> usize {
        match self {
            Item::Tab { depth, .. } | Item::Ghost { depth, .. } => *depth,
            Item::Folder(folder) => folder.depth,
        }
    }

    pub fn tab(&self) -> Option<&TabFace> {
        match self {
            Item::Tab { face, .. } => Some(face),
            Item::Folder(_) | Item::Ghost { .. } => None,
        }
    }
}

/// The outlines of the tabs of the space shown, as the shell gives them to
/// the sidebar.
#[derive(Clone, Default)]
pub struct Outline {
    /// The rows of the pinned tabs, in order: see
    /// [`browser_core::Session::pinned_rows`].
    pub pinned: Vec<OutlineRow>,
    /// The rows of the others, in order: see
    /// [`browser_core::Session::group_rows`].
    pub groups: Vec<OutlineRow>,
    /// The folder or group whose name is being changed, and its field.
    pub renaming: Option<(FolderId, Entity<TextField>)>,
    /// The folder or group whose row has the keys of the sidebar.
    pub keyed: Option<FolderId>,
    /// The folder or group whose card is open.
    pub editing: Option<FolderId>,
    /// What the pages of the tabs each folder holds say is unread.
    pub unread: HashMap<FolderId, Unread>,
}

impl Outline {
    /// Whether the other tabs are in a group: their rows are then those of
    /// their outline, and not each tab at the top.
    pub fn has_groups(&self) -> bool {
        self.groups
            .iter()
            .any(|row| matches!(row, OutlineRow::Folder { .. }))
    }

    /// The outline as it is while `folder` is carried: closed, its row
    /// stands for all it holds.
    pub fn carrying(mut self, folder: FolderId) -> Self {
        self.pinned = browser_core::rows_carrying(&self.pinned, folder);
        self.groups = browser_core::rows_carrying(&self.groups, folder);
        self
    }

    /// The items of `rows`, of the pinned tabs or the others, the tabs by
    /// their faces among `faces`: a tab a closed folder holds has no row.
    fn items_of(
        &self,
        rows: &[OutlineRow],
        faces: Vec<TabFace>,
        pinned: bool,
        under_menu: bool,
        items: &mut Vec<Item>,
    ) {
        let mut faces: HashMap<TabId, TabFace> =
            faces.into_iter().map(|face| (face.id, face)).collect();
        for row in rows {
            match row {
                OutlineRow::Tab { id, depth } => {
                    if let Some(face) = faces.remove(id) {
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
                    pinned,
                    icon: folder.icon(),
                    color: folder.color(),
                    depth: *depth,
                    tabs: *tabs,
                    renaming: self
                        .renaming
                        .as_ref()
                        .filter(|(renamed, _)| *renamed == folder.id())
                        .map(|(_, field)| field.clone()),
                    under_menu,
                    keyed: self.keyed == Some(folder.id()),
                    editing: self.editing == Some(folder.id()),
                    unread: self.unread.get(&folder.id()).copied(),
                })),
            }
        }
    }
}

/// The rows of the sidebar, in order: the pinned ones as their outline has
/// them, then the others as theirs does, a tab that a closed folder or
/// group holds left out. Without folders, the pinned tabs are at the top,
/// and without groups, the others each at the top after them.
pub fn items(tabs: Vec<TabFace>, outline: Option<&Outline>, under_menu: bool) -> Vec<Item> {
    let flat = |faces: Vec<TabFace>| faces.into_iter().map(|face| Item::Tab { face, depth: 0 });
    let Some(outline) =
        outline.filter(|outline| !outline.pinned.is_empty() || outline.has_groups())
    else {
        return flat(tabs).collect();
    };
    let (pinned, others): (Vec<TabFace>, Vec<TabFace>) =
        tabs.into_iter().partition(|face| face.pinned);
    let mut items = Vec::with_capacity(pinned.len() + others.len() + outline.groups.len());
    match outline.pinned.is_empty() {
        true => items.extend(flat(pinned)),
        false => outline.items_of(&outline.pinned, pinned, true, under_menu, &mut items),
    }
    match outline.has_groups() {
        true => outline.items_of(&outline.groups, others, false, under_menu, &mut items),
        false => items.extend(flat(others)),
    }
    items
}

/// Where links let go at each gap among `items`, the rows of the others
/// when they have groups, open: the position among all the tabs of the
/// space of the tab after the gap, or after the last. `from` is the
/// position of the first of the others. A closed group's tabs, not
/// listed, are all before the row after it.
pub fn link_positions(items: &[Item], from: usize) -> Vec<usize> {
    gaps(
        items.iter().map(|item| match item {
            Item::Tab { face, depth, .. } => Spot::Tab {
                depth: *depth,
                position: face.position,
            },
            Item::Folder(folder) => Spot::Group { tabs: folder.tabs },
            Item::Ghost { .. } => Spot::Group { tabs: 0 },
        }),
        from,
    )
}

/// A row of the others, as [`gaps`] counts them.
#[derive(Clone, Copy)]
enum Spot {
    Tab { depth: usize, position: usize },
    Group { tabs: usize },
}

/// See [`link_positions`].
fn gaps(spots: impl IntoIterator<Item = Spot>, from: usize) -> Vec<usize> {
    let mut gaps = Vec::new();
    let mut next = from;
    // Where the tabs of the group the rows are in end.
    let mut group_end: Option<usize> = None;
    for spot in spots {
        let top = !matches!(spot, Spot::Tab { depth, .. } if depth > 0);
        if top && let Some(end) = group_end.take() {
            next = next.max(end);
        }
        match spot {
            Spot::Tab { position, .. } => {
                gaps.push(position);
                next = position + 1;
            }
            Spot::Group { tabs } => {
                gaps.push(next);
                group_end = Some(next + tabs);
            }
        }
    }
    if let Some(end) = group_end {
        next = next.max(end);
    }
    gaps.push(next);
    gaps
}

/// Where a row stands in its outline: the folder or group it is in, none
/// at the top, and how deep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub folder: Option<FolderId>,
    pub depth: usize,
}

/// Where each of `items` stands in its outline, in their order: a row is
/// in the last folder above it a level up.
pub fn places<'a>(items: impl IntoIterator<Item = &'a Item>) -> Vec<Place> {
    // The folders the rows are in, a level at a time.
    let mut open: Vec<FolderId> = Vec::new();
    items
        .into_iter()
        .map(|item| {
            let depth = item.depth();
            open.truncate(depth);
            let place = Place {
                folder: depth.checked_sub(1).and_then(|up| open.get(up).copied()),
                depth,
            };
            match item {
                Item::Folder(folder) => open.push(folder.id),
                Item::Ghost { .. } => open.push(ghost_id()),
                Item::Tab { .. } => {}
            }
            place
        })
        .collect()
}

/// The rows of each folder of `rows`, at `depths`: from the folder's row
/// to the last of the rows after it that are deeper, as first and last
/// place, with the folder's depth.
pub fn regions(rows: &[Row], depths: &[usize]) -> Vec<(usize, usize, usize)> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| matches!(row, Row::Folder(_)))
        .map(|(start, _)| {
            let depth = depths[start];
            let held = depths[start + 1..]
                .iter()
                .take_while(|below| **below > depth)
                .count();
            (start, start + held, depth)
        })
        .collect()
}

/// The innermost of `regions` that holds the row at `at`: the folder it is
/// the row of, or the one it is in.
pub fn innermost(regions: &[(usize, usize, usize)], at: usize) -> Option<(usize, usize)> {
    regions
        .iter()
        .filter(|(first, last, _)| (*first..=*last).contains(&at))
        .max_by_key(|(first, ..)| *first)
        .map(|(first, last, _)| (*first, *last))
}

/// What the rows show of where a carried tab would go, let go onto a row:
/// the folder or group it would make, or the one it would join, with the
/// tab's place in it, before it is made. See [`preview`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preview {
    /// The heading of the folder or group it would make, at this depth: it
    /// stands right before the carried tab.
    pub ghost: Option<usize>,
    /// A row that would go a level further in, into that folder.
    pub deeper: Option<Row>,
    /// The row the carried tab stands next to, before it when `before`,
    /// after it otherwise; and how deep it stands.
    pub beside: Row,
    pub before: bool,
    pub depth: usize,
    /// The first row of the folder washed, the carried tab's place being
    /// its last unless this says another.
    pub first: Row,
    pub last: Option<Row>,
}

/// Where a carried tab would go let go onto `target`, among `rows`, each
/// with its depth and whether it is pinned, the carried tab's own left
/// out. Onto a folder or a group, it goes at its end, the whole of it
/// washed. Onto a tab of a group, it goes after that tab, the group
/// washed. Onto another tab, pinned or not, a folder or a group of the two
/// is made where the tab stands: its heading, then the carried tab, which
/// is let go where it is held, then the tab, a level in.
pub fn preview(rows: &[(Row, usize, bool)], target: Row) -> Option<Preview> {
    let at = rows.iter().position(|(row, ..)| *row == target)?;
    let (_, depth, pinned) = rows[at];
    // The last of the rows a folder at `start` holds.
    let end_of = |start: usize| {
        let depth = rows[start].1;
        start
            + rows[start + 1..]
                .iter()
                .take_while(|(_, below, _)| *below > depth)
                .count()
    };
    Some(match target {
        Row::Folder(_) => Preview {
            ghost: None,
            deeper: None,
            beside: rows[end_of(at)].0,
            before: false,
            depth: depth + 1,
            first: target,
            last: None,
        },
        Row::Tab(_) if !pinned && depth > 0 => {
            let group = rows[..at]
                .iter()
                .rposition(|(row, above, _)| matches!(row, Row::Folder(_)) && *above < depth)?;
            let end = end_of(group);
            Preview {
                ghost: None,
                deeper: None,
                beside: target,
                before: false,
                depth,
                first: rows[group].0,
                last: (end != at).then(|| rows[end].0),
            }
        }
        Row::Tab(_) => Preview {
            ghost: Some(depth),
            deeper: Some(target),
            beside: target,
            before: true,
            depth: depth + 1,
            first: Row::Folder(ghost_id()),
            last: Some(target),
        },
    })
}

/// The heading a carried tab would make, at `level`: a folder's row, faint,
/// with the name it would be given until it is named.
pub fn ghost_row(pinned: bool, level: f32, fold: Fold, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let name: SharedString = if pinned { NEW_FOLDER } else { NEW_GROUP }.into();
    let glyph = folder_glyph(1., None, None, cx);
    let row = row_end::ending(row("folder-ghost", glyph, SharedString::default(), fold))
        .opacity(GHOST)
        .child(
            div()
                .relative()
                .left(px(-fold.drift()))
                .flex_1()
                .min_w_0()
                .truncate()
                .opacity(fold.copy())
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink_2)
                .child(name),
        )
        .child(caret_end(1., fold, cx));
    indented(row, indent(level, fold)).into_any_element()
}

/// How long a carried tab rests over the middle of a row before the rows
/// show what letting it go there makes: passing over rows, nothing moves.
pub const REST: std::time::Duration = std::time::Duration::from_millis(350);

/// How faint the heading a carried tab would make is.
const GHOST: f32 = 0.55;

/// Whether a row that was listed `before` is now in another folder or at
/// another depth, among the rows `now`: a tab joined a folder or a group,
/// or left one, a folder or a group was made of tabs, or went and left
/// them. Its rows then travel to where they go, along and across.
pub fn regrouped(before: &HashMap<Row, Place>, now: &[(Row, Place)]) -> bool {
    now.iter()
        .any(|(row, place)| before.get(row).is_some_and(|was| was != place))
}

/// The rows of `rows` but that of `tab`.
fn without(rows: &[OutlineRow], tab: TabId) -> Vec<OutlineRow> {
    rows.iter()
        .filter(|row| !matches!(row, OutlineRow::Tab { id, .. } if *id == tab))
        .cloned()
        .collect()
}

/// The rows of `rows` but that of `folder`, which is closed.
fn without_folder(rows: &[OutlineRow], folder: FolderId) -> Vec<OutlineRow> {
    rows.iter()
        .filter(
            |row| !matches!(row, OutlineRow::Folder { folder: each, .. } if each.id() == folder),
        )
        .cloned()
        .collect()
}

/// What a tab or a folder let go among the rows asks for. `items` are the rows as they
/// were drawn before it was taken, `outline` their outlines, and
/// `pinned_tabs` how many tabs of the space are pinned, those a closed
/// folder holds too.
pub fn landed(items: &[Row], outline: &Outline, pinned_tabs: usize) -> crate::tab_drag::Place {
    let items = items.to_vec();
    let pinned = outline.pinned.clone();
    let pinned_rows = pinned.len();
    // Without a group, the others are each at the top, in the list's order.
    let groups = outline.has_groups().then(|| outline.groups.clone());
    // A folder goes after the row above, as a tab does: in an open folder,
    // it is in it. A group goes among the others, in no other.
    let folder_moved = {
        let (pinned, groups) = (pinned.clone(), groups.clone().unwrap_or_default());
        move |folder: FolderId, to: usize, items: &[Row]| {
            let from = items.iter().position(|row| *row == Row::Folder(folder))?;
            let place = match to.checked_sub(pinned.len()) {
                _ if from < pinned.len() => {
                    browser_core::place_between(&without_folder(&pinned, folder), to)
                }
                Some(to) => browser_core::place_at_top(&without_folder(&groups, folder), to),
                None => return None,
            };
            Some(Intent::Folder(FolderAsk::PlaceFolder(folder, place)))
        }
    };
    // What a tab let go at the position `to` among the rows asks for: it
    // goes after the row above where it was let go.
    let moved = move |tab: TabId, to: usize, items: &[Row]| {
        let from = items.iter().position(|row| *row == Row::Tab(tab))?;
        if from < pinned.len() {
            let place = browser_core::place_between(&without(&pinned, tab), to);
            return Some(Intent::Folder(FolderAsk::Place(tab, place)));
        }
        // Among the others, which follow every pinned row.
        let to = to - pinned.len();
        Some(match &groups {
            Some(groups) => {
                let place = browser_core::place_between(&without(groups, tab), to);
                Intent::Folder(FolderAsk::PlaceUnpinned(tab, place))
            }
            None => Intent::MoveTab(tab, to + pinned_tabs),
        })
    };
    // What a row let go with those of the other kind asks for: a place in
    // their outline, which the row is not in.
    let (among_pinned, among_others) = (outline.pinned.clone(), outline.groups.clone());
    let is_pinned = move |items: &[Row], row: Row| {
        let at = items.iter().position(|each| *each == row)?;
        Some(at < pinned_rows)
    };
    std::rc::Rc::new(move |landed| {
        use crate::tab_drag::Landed;
        match landed {
            Landed::Across { tab, to, out } => {
                let crossed = Intent::Folder(match is_pinned(&items, Row::Tab(tab))? {
                    true => {
                        // Past the pinned rows left without it.
                        let to = to.checked_sub(pinned_rows - 1)?;
                        let place = browser_core::place_between(&among_others, to);
                        FolderAsk::PlaceUnpinned(tab, place)
                    }
                    false => FolderAsk::Place(tab, browser_core::place_between(&among_pinned, to)),
                });
                Some(match out {
                    true => Intent::OutOfSplit(tab, Some(Box::new(crossed))),
                    false => crossed,
                })
            }
            Landed::FolderAcross { folder, to } => Some(Intent::Folder(
                match is_pinned(&items, Row::Folder(folder))? {
                    true => {
                        let to = to.checked_sub(pinned_rows - 1)?;
                        let place = browser_core::place_at_top(&among_others, to);
                        FolderAsk::UnpinFolder(folder, place)
                    }
                    false => {
                        let place = browser_core::place_between(&among_pinned, to);
                        FolderAsk::PinGroup(folder, place)
                    }
                },
            )),
            Landed::IntoSplit { tab, beside, after } => {
                Some(Intent::SplitBeside(tab, beside, after))
            }
            Landed::OutOfSplit { tab, to } => Some(Intent::OutOfSplit(
                tab,
                moved(tab, to, &items).map(Box::new),
            )),
            Landed::Moved { tab, to } => moved(tab, to, &items),
            Landed::Clicked(tab) => Some(Intent::Activate(tab)),
            Landed::FolderMoved { folder, to } => folder_moved(folder, to, &items),
            Landed::FolderOnto { folder, row } => match items.get(row)? {
                Row::Folder(into) => {
                    let place = OutlinePlace {
                        folder: Some(*into),
                        index: usize::MAX,
                    };
                    // Only the pinned ones take one in: a group is pinned.
                    let group = items[pinned_rows..].contains(&Row::Folder(folder));
                    Some(Intent::Folder(match group {
                        true => FolderAsk::PinGroup(folder, place),
                        false => FolderAsk::PlaceFolder(folder, place),
                    }))
                }
                Row::Tab(_) => None,
            },
            Landed::FolderClicked(folder) => Some(Intent::Folder(FolderAsk::Toggle(folder))),
            Landed::Onto { tab, row } => match items.get(row)? {
                // Into the folder or the group, at its end.
                Row::Folder(folder) => {
                    let place = OutlinePlace {
                        folder: Some(*folder),
                        index: usize::MAX,
                    };
                    Some(Intent::Folder(match row < pinned_rows {
                        true => FolderAsk::Place(tab, place),
                        false => FolderAsk::PlaceUnpinned(tab, place),
                    }))
                }
                Row::Tab(onto) if *onto != tab => {
                    Some(Intent::Folder(FolderAsk::FoldTogether(tab, *onto)))
                }
                Row::Tab(_) => None,
            },
        }
    })
}

/// What a row shows of a carried tab that would be let go onto it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Onto {
    /// The tab is over the middle of the row, and would be let go onto it.
    pub now: bool,
    /// What letting it go there does, which the rows show: see [`preview`].
    pub says: &'static str,
}

/// How much of the accent washes over a row a tab would be let go onto: a
/// little more than over a tab picked with others, to tell the two apart.
const ONTO_TINT: f32 = 0.16;

/// How far a row is the target of a carried tab, which fades in and out
/// as the tab comes over its middle and leaves it.
pub fn onto_shown(key: gpui::ElementId, onto: Onto, window: &mut Window, cx: &mut App) -> f32 {
    let target = if onto.now { 1. } else { 0. };
    motion::follow(key, target, Timing::FAST, window, cx)
}

/// The fill of a row that is `shown` the target of a carried tab, over its
/// own `fill`: washed with the accent.
pub fn onto_fill(fill: gpui::Rgba, shown: f32, cx: &App) -> gpui::Rgba {
    motion::mix(fill, cx.theme().colors().accent, ONTO_TINT * shown)
}

/// The edge of a row that is `shown` the target of a carried tab: a line
/// of the accent inside it, laid over it.
pub fn onto_edge(shown: f32, cx: &App) -> Option<AnyElement> {
    (shown > 0.).then(|| {
        div()
            .absolute()
            .inset_0()
            .rounded(px(ROW_RADIUS))
            .border_1()
            .border_color(faded(cx.theme().colors().accent, shown))
            .into_any_element()
    })
}

/// What a row that is `shown` the target of a carried tab says letting the
/// tab go does, at its end. The rail has no room for it.
pub fn onto_says(onto: Onto, shown: f32, fold: Fold, cx: &App) -> Option<AnyElement> {
    let opacity = shown * fold.copy();
    (opacity > 0. && !onto.says.is_empty()).then(|| {
        div()
            .flex_none()
            .opacity(opacity)
            .text_size(px(fndn::tokens::TEXT_XS))
            .text_color(cx.theme().colors().accent)
            .child(onto.says)
            .into_any_element()
    })
}

/// How far each row of a card is its first, and its last, from the share of
/// its room each takes: as a folder closes, its own row becomes the last.
pub fn card_ends(shares: &[f32]) -> Vec<[f32; 2]> {
    let mut last = 1.;
    let mut ends: Vec<[f32; 2]> = shares
        .iter()
        .rev()
        .map(|share| {
            let own = [0., last];
            last = f32::min(last, 1. - share);
            own
        })
        .collect();
    ends.reverse();
    if let Some(first) = ends.first_mut() {
        first[0] = 1.;
    }
    ends
}

/// How far in a row at `depth` starts, as far as the sidebar is open.
pub fn indent(level: f32, fold: Fold) -> f32 {
    LEVEL * level * fold.openness()
}

/// What is around a folder's row in the list, as it is drawn.
pub struct Around<'a> {
    /// How deep in its outline it is, on its way to another level too.
    pub level: f32,
    /// What a carried tab let go onto it would do.
    pub onto: Onto,
    /// The drag of the list, which can carry it.
    pub drag: &'a TabDrag,
}

/// A folder's row, or a group's: a heading. Its glyph, a folder open or
/// closed, in the hue of a group, then its name in the first ink and a
/// caret at the row's end, which turns down as it opens; or the field that
/// changes its name. A click opens or closes it.
pub fn folder_row(
    folder: Present<FolderFace>,
    around: Around,
    fold: Fold,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Around { level, onto, drag } = around;
    let colors = cx.theme().colors();
    let Present {
        item: folder,
        leaving,
        ..
    } = folder;
    let id = folder.id;
    let key = |part: &'static str| gpui::ElementId::NamedInteger(part.into(), id.as_u64());
    // The glyph goes from closed to open as the folder opens, a crossfade
    // in place, and the caret turns with it.
    let open = motion::follow(
        key("folder-open"),
        if folder.open { 1. } else { 0. },
        Timing::BASE,
        window,
        cx,
    );
    let turn = motion::follow(
        key("folder-turn"),
        if folder.open { 1. } else { 0. },
        Timing::MOVE,
        window,
        cx,
    );
    // The row a carried tab would be let go onto says what letting it go
    // does; the folder's rows are washed with the accent, all together:
    // see [`onto_wash`].
    let shown = onto_shown(key("folder-onto"), onto, window, cx);
    let glyph = folder_glyph(open, folder.icon, folder.color, cx);
    // The glyph is a button of its own, which opens the folder's card: the
    // rest of the row opens or closes the folder. In the rail the row is
    // little more than its glyph, and stays a whole.
    let (on_glyph, on_glyph_hover) = motion::hover(key("folder-glyph-hover"), window, cx);
    let button = (folder.renaming.is_none() || folder.editing) && !leaving && fold.copy() == 1.;
    let glyph = match button {
        true => glyph_button(
            glyph,
            id,
            folder.editing,
            (on_glyph, on_glyph_hover),
            on_intent.clone(),
            cx,
        ),
        false => glyph,
    };
    // A press on the glyph is the button's: the row is not pressed with it.
    let pressed_with_row = !(button && on_glyph > 0.);
    let renaming = folder.renaming.clone().filter(|_| fold.copy() > 0.);
    // Closed, it says what its tabs have unread, as a live folder does;
    // open, its tabs say it.
    let unread = folder
        .unread
        .filter(|_| renaming.is_none() && !folder.open && fold.copy() > 0. && shown == 0.)
        .map(|unread| {
            div()
                .flex_none()
                .opacity(fold.copy() * (1. - open))
                .child(crate::tab_face::unread_end(unread, cx))
        });
    // In the rail, what a closed folder has unread is a dot, as a tab's is.
    let dot = folder
        .unread
        .and_then(|_| crate::tab_face::corner_dot((1. - fold.copy()) * (1. - open), cx));
    let glyph = match dot {
        Some(dot) => div()
            .relative()
            .size(px(GLYPH))
            .child(glyph)
            .child(dot)
            .into_any_element(),
        None => glyph,
    };
    let pressed = pressed_with_row.then_some(colors.hover_2);
    let fill = row_fill(faded(colors.hover, 0.), pressed, None, fold);
    let row = row_on(
        key("folder"),
        Some(fill),
        glyph,
        SharedString::default(),
        fold,
    )
    .map(|row| match &renaming {
        Some(field) => row.child(renaming_field(field.clone(), fold)),
        None => row.child(heading(folder.name.clone(), fold, cx)),
    })
    .children(onto_says(onto, shown, fold, cx))
    .when(folder.keyed && renaming.is_none(), |row| {
        row.child(row_ring(fold, cx))
    })
    .children(unread)
    // Renamed with its card open, it keeps its caret.
    .when(renaming.is_none() || folder.editing, |row| {
        row_end::ending(row).child(caret_end(turn, fold, cx))
    });
    let row = match renaming {
        // The name is then changed where it stands, the field in its
        // place, as a name is edited in a list of files. Enter keeps the
        // name, Escape leaves it as it was, and so does a press anywhere
        // else.
        Some(_) => {
            let ask = on_intent.clone();
            let away = on_intent.clone();
            let editing = folder.editing;
            row.cursor_text()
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
                        // With its card open, Tab goes on to it.
                        "tab" if editing && !event.keystroke.modifiers.control => {
                            cx.stop_propagation();
                            let back = event.keystroke.modifiers.shift;
                            ask(Intent::Folder(FolderAsk::ToCard(back)), window, cx)
                        }
                        _ => {}
                    },
                )
                // With its card open, a press outside closes the card, which
                // then keeps the name: one in the card is not outside.
                .when(!editing, |row| {
                    row.on_mouse_down_out(move |_, window, cx| {
                        away(Intent::Folder(FolderAsk::Renamed(true)), window, cx)
                    })
                })
        }
        // Its name is on the row: a tooltip only says what its count counts.
        None => row.when(!leaving, |row| {
            let toggle = {
                let on_intent = on_intent.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on_intent(Intent::Folder(FolderAsk::Toggle(id)), window, cx)
                }
            };
            let under_menu = folder.under_menu;
            let told = folder
                .unread
                .filter(|_| !folder.open && !under_menu)
                .map(crate::tab_face::unread_words)
                .map(|unread| SharedString::from(format!("{} · {unread}", folder.name)));
            let grip = drag.folder_grip(key("folder-grip"), id, {
                let folder = folder.clone();
                move |window, cx| carried_folder(&folder, fold, window, cx)
            });
            let told = told.filter(|_| !drag.is_on());
            row.when_some(told, |row, told| {
                row.tooltip(move |_, cx| Tooltip::build(told.clone(), None, cx))
            })
            .on_click(toggle)
            .map(|row| {
                context_menu::asking(row, under_menu, move |at, window, cx| {
                    on_intent(Intent::Folder(FolderAsk::Menu(id, at)), window, cx)
                })
            })
            .child(grip)
        }),
    };
    let row = row.child(crate::aimed_tab::mark_folder(id));
    // A press on the row is not outside the folder's card.
    crate::space_bar::noted(
        div().child(indented(row, indent(level, fold))),
        crate::space_bar::Trigger::FolderRow(id),
    )
    .into_any_element()
}

/// A folder as it is carried under the pointer: its row, closed.
fn carried_folder(
    folder: &FolderFace,
    fold: Fold,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let glyph = folder_glyph(0., folder.icon, folder.color, cx);
    let row = row("folder-carried", glyph, SharedString::default(), fold).child(heading(
        folder.name.clone(),
        fold,
        cx,
    ));
    crate::sidebar::lifted(vec![row.into_any_element()], fold, window, cx)
}

/// The room round a folder's glyph that its button fills under the pointer:
/// that of the box at the row's end, as far from its top and bottom.
const GLYPH_BUTTON: f32 = row_end::SIZE;

/// A folder's glyph as a button of its own, which opens its card, `hovered`
/// of the way under the pointer. It stands round the glyph, which does not
/// move, with the corners of a row's buttons: hover-2 under the pointer, a step past
/// the row's own hover, and the strong line pressed, as a secondary
/// button's hover. While the card is open, `editing`, it keeps the hover-2
/// of an open ghost button, and a click on it closes the card: a press on
/// the row is not outside the card. The card stands under it.
fn glyph_button(
    glyph: AnyElement,
    folder: FolderId,
    editing: bool,
    (hovered, on_hover): (f32, impl Fn(&bool, &mut Window, &mut App) + 'static),
    on_intent: IntentHandler,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let out = (GLYPH_BUTTON - GLYPH) / 2.;
    let button = div()
        .id(gpui::ElementId::NamedInteger(
            "folder-glyph".into(),
            folder.as_u64(),
        ))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(GLYPH_BUTTON))
        .m(px(-out))
        .rounded(px(row_end::RADIUS))
        .cursor_pointer()
        .bg(match editing {
            true => colors.hover_2,
            false => faded(colors.hover_2, hovered),
        })
        .active(|button| button.bg(colors.line_strong))
        .on_hover(on_hover)
        .child(glyph)
        .on_click(move |_: &ClickEvent, window, cx| {
            // The row under it would take the click as its own.
            cx.stop_propagation();
            on_intent(Intent::Folder(FolderAsk::Edit(folder)), window, cx)
        });
    // The card stands by the button: its bounds are noted as drawn.
    crate::space_bar::noted(
        div().flex_none().child(button),
        crate::space_bar::Trigger::Folder(folder),
    )
    .into_any_element()
}

/// A folder's name as its row shows it, in the first ink. It fades and
/// drifts away as the sidebar folds, as a tab's title does.
pub fn heading(name: SharedString, fold: Fold, cx: &App) -> AnyElement {
    div()
        .relative()
        .left(px(-fold.drift()))
        .flex_1()
        .min_w_0()
        .truncate()
        .opacity(fold.copy())
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().colors().ink)
        .child(name)
        .into_any_element()
}

/// The caret at the end of a folder's row, in the box a pinned tab's pin
/// is in, `turn` of the way from pointing right, closed, to pointing down,
/// open. It fades as the sidebar folds, the rail having no room for it.
pub fn caret_end(turn: f32, fold: Fold, cx: &App) -> AnyElement {
    row_end::boxed()
        .opacity(fold.copy())
        .child(
            svg()
                .path(IconName::CaretRight.path())
                .size(px(row_end::GLYPH))
                .text_color(cx.theme().colors().ink_3)
                .with_transformation(Transformation::rotate(percentage(turn * 0.25))),
        )
        .into_any_element()
}

/// A folder's glyph, `open` from 0, closed, to 1, open: the icon the user
/// gave it, or fndn's folder, the closed one fading into the open one; in
/// the colour the user gave it, or the second ink. In the glyph's place of
/// a tab.
pub fn folder_glyph(
    open: f32,
    icon: Option<SpaceIcon>,
    color: Option<SpaceColor>,
    cx: &App,
) -> AnyElement {
    let ink = match color {
        Some(color) => crate::space_bar::color_of(color, cx.theme()),
        None => cx.theme().colors().ink_2,
    };
    if let Some(icon) = icon {
        return Icon::new(crate::space_bar::icon_of(icon))
            .size(px(GLYPH))
            .color(ink)
            .into_any_element();
    }
    let layer = |glyph: IconName, opacity: f32| {
        div()
            .absolute()
            .inset_0()
            .opacity(opacity)
            .child(Icon::new(glyph).size(px(GLYPH)).color(ink))
    };
    div()
        .relative()
        .flex_none()
        .size(px(GLYPH))
        .when(open < 1., |glyph| {
            glyph.child(layer(IconName::Folder, 1. - open))
        })
        .when(open > 0., |glyph| {
            glyph.child(layer(IconName::FolderOpen, open))
        })
        .into_any_element()
}

/// The fill of what a carried tab would be let go into: the accent, faint.
pub fn wash_fill(cx: &App) -> gpui::Rgba {
    faded(cx.theme().colors().accent, ONTO_TINT)
}

/// A wash behind the rows of a folder, from `top` to `bottom` of
/// the list, `shown` of the way in: one shape, so that no two layers of its
/// fill add up where rows meet or pass each other. Its corners are those of
/// the rows, which reach its edges.
pub fn card_layer(fill: gpui::Rgba, shown: f32, top: f32, bottom: f32) -> Option<AnyElement> {
    (shown > 0.).then(|| {
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(top))
            .h(px(bottom - top))
            .rounded(px(ROW_RADIUS))
            .bg(fill)
            .opacity(shown)
            .into_any_element()
    })
}

/// How much of the ink is in the edge of a folder's card: faint, and told
/// from the canvas in light as in dark, where fndn's line is the canvas's
/// own grey or near it.
const EDGE_INK: f32 = 0.09;
/// How wide the edge of a folder's card is. It stands around the rows, in
/// the gap between two: no fill of a row goes under it or over it. What
/// clips the rows leaves it this room.
pub const CARD_EDGE: f32 = 1.;

/// The card of a folder, behind its rows: in fndn's inset, with a faint
/// edge around them.
pub fn folder_card(shown: f32, top: f32, bottom: f32, cx: &App) -> Option<AnyElement> {
    let colors = cx.theme().colors();
    (shown > 0.).then(|| {
        div()
            .absolute()
            .left(px(-CARD_EDGE))
            .right(px(-CARD_EDGE))
            .top(px(top - CARD_EDGE))
            .h(px(bottom - top + 2. * CARD_EDGE))
            // Around the corners of the rows.
            .rounded(px(ROW_RADIUS + CARD_EDGE))
            .bg(colors.inset)
            .border(px(CARD_EDGE))
            .border_color(faded(colors.ink, EDGE_INK))
            .opacity(shown)
            .into_any_element()
    })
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

/// The tabs that are listed, of `tabs`: all but those a closed folder or
/// group holds.
pub fn listed(tabs: &[TabFace], outline: &Outline) -> Vec<TabFace> {
    let shown = |rows: &[OutlineRow]| -> HashSet<TabId> {
        rows.iter()
            .filter_map(|row| match row {
                OutlineRow::Tab { id, .. } => Some(*id),
                OutlineRow::Folder { .. } => None,
            })
            .collect()
    };
    let pinned = (!outline.pinned.is_empty()).then(|| shown(&outline.pinned));
    let others = outline.has_groups().then(|| shown(&outline.groups));
    tabs.iter()
        .filter(|tab| {
            let rows = if tab.pinned { &pinned } else { &others };
            rows.as_ref().is_none_or(|rows| rows.contains(&tab.id))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_let_go_with_the_other_kind_goes_in_their_outline() {
        use crate::tab_drag::Landed;
        use browser_core::{Placement, Session};
        let mut session = Session::new();
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|url| session.open(url, Placement::End, true));
        session.pin(a);
        let folder = session.fold_tabs(&[a]).expect("a folder");
        session.pin(b);
        // The folder, a, b; then c, d.
        let outline = Outline {
            pinned: session.pinned_rows(),
            groups: session.group_rows(),
            ..Default::default()
        };
        let items = [
            Row::Folder(folder),
            Row::Tab(a),
            Row::Tab(b),
            Row::Tab(c),
            Row::Tab(d),
        ];
        let place = landed(&items, &outline, 2);
        let at = |folder, index| OutlinePlace { folder, index };
        let asked = |landed| match place(landed) {
            Some(Intent::Folder(ask)) => ask,
            _ => panic!("it is asked of the folders"),
        };
        let across = |tab, to| Landed::Across {
            tab,
            to,
            out: false,
        };
        // Up into the folder, after a.
        assert_eq!(
            asked(across(c, 2)),
            FolderAsk::Place(c, at(Some(folder), 1))
        );
        // Down between c and d, and before c.
        assert_eq!(
            asked(across(b, 3)),
            FolderAsk::PlaceUnpinned(b, at(None, 1))
        );
        assert_eq!(
            asked(across(b, 2)),
            FolderAsk::PlaceUnpinned(b, at(None, 0))
        );
        // The folder, taken closed, after c.
        let outline = outline.carrying(folder);
        let items = [Row::Folder(folder), Row::Tab(b), Row::Tab(c), Row::Tab(d)];
        let place = landed(&items, &outline, 2);
        let Some(Intent::Folder(ask)) = place(Landed::FolderAcross { folder, to: 2 }) else {
            panic!("it is asked of the folders");
        };
        assert_eq!(ask, FolderAsk::UnpinFolder(folder, at(None, 1)));
    }

    #[test]
    fn a_closing_folder_becomes_the_last_row_of_its_card() {
        assert_eq!(card_ends(&[1.]), [[1., 1.]]);
        assert_eq!(card_ends(&[1., 1., 1.]), [[1., 0.], [0., 0.], [0., 1.]]);
        // Half closed, it is half the last.
        assert_eq!(card_ends(&[1., 0.5]), [[1., 0.5], [0., 1.]]);
    }

    fn folder_item(id: u64, depth: usize) -> Item {
        Item::Folder(FolderFace {
            id: FolderId::from_u64(id),
            name: SharedString::default(),
            open: true,
            pinned: true,
            icon: None,
            color: None,
            depth,
            tabs: 0,
            renaming: None,
            under_menu: false,
            keyed: false,
            editing: false,
            unread: None,
        })
    }

    #[test]
    fn a_row_is_in_the_last_folder_above_it_a_level_up() {
        let f = FolderId::from_u64;
        // A folder 1 holding folder 2, then a row of each level under them,
        // and a folder 3 at the top.
        let items = [
            folder_item(1, 0),
            folder_item(2, 1),
            folder_item(4, 2),
            folder_item(5, 1),
            folder_item(3, 0),
        ];
        let places: Vec<(Option<FolderId>, usize)> = places(&items)
            .into_iter()
            .map(|place| (place.folder, place.depth))
            .collect();
        assert_eq!(
            places,
            [
                (None, 0),
                (Some(f(1)), 1),
                (Some(f(2)), 2),
                (Some(f(1)), 1),
                (None, 0)
            ]
        );
    }

    #[test]
    fn a_tab_carried_onto_another_shows_the_folder_it_would_make() {
        let f = FolderId::from_u64;
        let t = |id| Row::Tab(TabId::from_u64(id));
        // Pinned: a tab, a folder of two. Others: a tab, a group of two.
        let rows = [
            (t(1), 0, true),
            (Row::Folder(f(1)), 0, true),
            (t(2), 1, true),
            (t(3), 1, true),
            (t(4), 0, false),
            (Row::Folder(f(2)), 0, false),
            (t(5), 1, false),
            (t(6), 1, false),
        ];
        // Onto a tab at the top: a heading, the carried tab before it, it a
        // level in, all washed from the heading.
        assert_eq!(
            preview(&rows, t(1)),
            Some(Preview {
                ghost: Some(0),
                deeper: Some(t(1)),
                beside: t(1),
                before: true,
                depth: 1,
                first: Row::Folder(ghost_id()),
                last: Some(t(1)),
            })
        );
        // Onto a pinned tab in a folder: a folder in that folder.
        let into = preview(&rows, t(2)).expect("a preview");
        assert_eq!((into.ghost, into.depth), (Some(1), 2));
        // Onto a folder: at its end, the folder washed.
        let onto = preview(&rows, Row::Folder(f(1))).expect("a preview");
        assert_eq!(
            (onto.beside, onto.before, onto.depth, onto.first),
            (t(3), false, 1, Row::Folder(f(1)))
        );
        assert_eq!(onto.ghost, None);
        // Onto a tab of a group: after it, the whole group washed to its
        // last row.
        let join = preview(&rows, t(5)).expect("a preview");
        assert_eq!((join.beside, join.before, join.depth), (t(5), false, 1));
        assert_eq!((join.first, join.last), (Row::Folder(f(2)), Some(t(6))));
        assert_eq!(join.ghost, None);
        // Onto the last tab of a group, the carried tab is its last.
        assert_eq!(preview(&rows, t(6)).expect("a preview").last, None);
        // Onto a tab of the others at the top: a group.
        assert_eq!(preview(&rows, t(4)).expect("a preview").ghost, Some(0));
    }

    #[test]
    fn a_folder_s_card_runs_from_its_row_to_the_last_it_holds() {
        let f = FolderId::from_u64;
        let t = |id| Row::Tab(TabId::from_u64(id));
        // A folder holding a tab and a folder of one tab, then a tab at
        // the top, then a closed folder with none listed.
        let rows = [
            Row::Folder(f(1)),
            t(1),
            Row::Folder(f(2)),
            t(2),
            t(3),
            Row::Folder(f(3)),
        ];
        let depths = [0, 1, 1, 2, 0, 0];
        let regions = regions(&rows, &depths);
        assert_eq!(regions, [(0, 3, 0), (2, 3, 1), (5, 5, 0)]);
        // The pointer on a tab of the inner folder shows the inner folder;
        // on a tab of the outer, the outer; at the top, none.
        assert_eq!(innermost(&regions, 3), Some((2, 3)));
        assert_eq!(innermost(&regions, 1), Some((0, 3)));
        assert_eq!(innermost(&regions, 4), None);
        assert_eq!(innermost(&regions, 5), Some((5, 5)));
    }

    #[test]
    fn rows_travel_when_one_changes_folder_or_depth_and_not_otherwise() {
        let f = FolderId::from_u64;
        let at = |folder: Option<u64>, depth| Place {
            folder: folder.map(f),
            depth,
        };
        let before: HashMap<Row, Place> = [
            (Row::Folder(f(1)), at(None, 0)),
            (Row::Folder(f(2)), at(Some(1), 1)),
        ]
        .into();
        // The same places, and a row that was not there before: nothing.
        let same = [
            (Row::Folder(f(1)), at(None, 0)),
            (Row::Folder(f(2)), at(Some(1), 1)),
            (Row::Folder(f(3)), at(Some(1), 1)),
        ];
        assert!(!regrouped(&before, &same));
        // One that went out of its folder: they travel.
        let out = [
            (Row::Folder(f(1)), at(None, 0)),
            (Row::Folder(f(2)), at(None, 0)),
        ];
        assert!(regrouped(&before, &out));
    }

    fn tab(depth: usize, position: usize) -> Spot {
        Spot::Tab { depth, position }
    }

    #[test]
    fn links_land_before_each_row_of_the_others_and_after_the_last() {
        // Two pinned tabs, then c, an open group of d and e, and f.
        let rows = [
            tab(0, 2),
            Spot::Group { tabs: 2 },
            tab(1, 3),
            tab(1, 4),
            tab(0, 5),
        ];
        assert_eq!(gaps(rows, 2), [2, 3, 3, 4, 5, 6]);
    }

    #[test]
    fn links_land_past_the_tabs_a_closed_group_hides() {
        // A closed group of three, the second of them in view, then g.
        let rows = [Spot::Group { tabs: 3 }, tab(1, 1), tab(0, 3)];
        assert_eq!(gaps(rows, 0), [0, 1, 3, 4]);
        // Closed and last, with none in view.
        assert_eq!(gaps([tab(0, 0), Spot::Group { tabs: 2 }], 0), [0, 1, 3]);
    }
}
