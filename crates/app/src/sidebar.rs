//! The sidebar: where the user is, and their tabs.
//!
//! It shows what it is given and reports what the user asks for as an
//! [`Intent`]; it changes nothing itself.
//!
//! It follows fndn's sidebar. Folded, it is a rail: only its width changes,
//! so every glyph stays where it was, while the texts fade and drift away and
//! the rows narrow to squares. The page beside it follows its edge. The rows
//! share one highlight that glides with the pointer; the active tab's row is
//! filled, and a row that is pressed takes the same fill. A tab that opens
//! makes its room, and one that closes gives it back. A click with `Ctrl`
//! or `Shift` held picks tabs together (see [`browser_core::TabSelection`]):
//! their rows are washed with the accent.
//! The pinned tabs come first, and a hairline rules them off from the others
//! while there are both. A pinned tab's row has a pin where the others have
//! their close button. A tab is dragged to another place among those of its
//! kind, as [`tab_drag`](crate::tab_drag) has it: the others make room where
//! it would land. The rows of a split are framed as one; a tab carried in
//! among them has its place framed with them, and goes in the split there.
//!
//! The favorites stand over the tabs, the same in every space: see
//! [`favorites_grid`].
//!
//! What it holds, and in which order, is the window's layout's: see
//! [`Block`]. The row that opens a tab directly after the tabs is the last
//! row of their list, and scrolls with it.
//!
//! With more tabs than fit, the list scrolls. When the user goes to another
//! tab, the active tab is moved, or the room changes, it scrolls by the least
//! that shows that tab whole. In between, the user scrolls it where they like,
//! and it scrolls under a tab that is carried near an end of it. When they
//! have scrolled the active tab out of view, a pill over the edge it went
//! past brings the list back to it.
//!
//! Two fingers swiped sideways go to the space before or after, open or
//! folded to a rail: see [`space_swipe`].

use crate::{
    address_field::AddressField,
    context_menu,
    downloads_button::DownloadsButton,
    extensions_panel::ExtensionsButton,
    favorites_grid,
    link_drop::{self, LinksOver},
    media_row::{self, MediaRow},
    mod_view::ModViews,
    navigation::{self, NavButtons, shortcut},
    row_end::{self, RowButton},
    shell::{Intent, IntentHandler},
    sidebar_folders::{self, Item, Onto, Outline},
    sidebar_live::{self, LiveFace},
    space_bar::{self, SpaceBar, Spaces},
    space_swipe,
    tab_drag::{self, Group, Row, Slots, SplitRows, TabDrag},
    tab_face::{SplitEnd, TOOL, TabFace, pick_of, tool},
    tab_name::{self, TabNameAsk},
    tab_strip::{moved, scroll_showing},
    update_button::UpdateButton,
    window_controls,
};
use browser_core::{Command, Keymap, TabId, settings::Side};
use fndn::{
    ActiveTheme as _, Elevated as _, GlideList, Icon, IconName, Kbd, TextField, Tooltip, elevation,
    motion::{self, Present, Timing, faded, mix},
    tokens,
};
use std::{collections::HashMap, rc::Rc};

use fndn::layer::layer;
use gpui::{
    AnyElement, App, AppContext as _, Axis, ClickEvent, ElementId, EmptyView, Entity, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels,
    Point, RenderOnce, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled, Window, anchored, div, point, prelude::FluentBuilder as _, px,
};

/// The widths of the sidebar: open as it comes, the least and the most the
/// user can make it by its edge, and folded to a rail.
pub const WIDTH: f32 = 224.;
pub const LEAST_WIDTH: f32 = 180.;
pub const MOST_WIDTH: f32 = 480.;
const RAIL: f32 = 52.;
/// The band along the sidebar's inner edge that resizes it: its padding,
/// as wide as the gutter between the panes of a split.
const EDGE: f32 = PADDING;
/// The room around what the sidebar holds.
pub const PADDING: f32 = 8.;
/// The height of a row, and of the address field over the rows. The rows
/// are those of fndn's sidebar at its small size, the size beside content
/// set at 13px: 28px high, with 16px glyphs and the chip's corners.
pub const ROW_HEIGHT: f32 = 28.;
pub(crate) const ROW_GAP: f32 = 1.;
pub(crate) const ROW_RADIUS: f32 = tokens::RADIUS_CHIP;
/// A row's padding at its start, and the box its glyph sits in: together
/// they put the glyph in the middle of the rail. The box is the same at
/// every size of the rows.
pub(crate) const ROW_INSET: f32 = 8.;
const GLYPH_BOX: f32 = 20.;
pub(crate) const GLYPH: f32 = 16.;
/// The room between the icon, the title and the buttons of a row.
pub(crate) const ITEM_GAP: f32 = 6.;
/// The name of the lists of rows the highlight glides between: the live
/// folders and the tabs.
pub(crate) const GLIDE: &str = "sidebar";
/// From the start of one row of the list to the start of the next.
const PITCH: f32 = ROW_HEIGHT + ROW_GAP;
/// What puts the fold button in the middle of the rail.
const TOOL_INSET: f32 = (RAIL - TOOL) / 2. - PADDING;

#[derive(IntoElement)]
pub struct Sidebar {
    /// A bar runs above the sidebar, which then needs no room of its own at
    /// the top.
    under_top_bar: bool,
    /// It lies over the page, as a card of its own: see [`Sidebar::floating`].
    floating: bool,
    /// How far below its top and above its foot the page beside it starts
    /// and ends: its edge's handle keeps to the page's side.
    page_span: (f32, f32),
    /// The system's own window buttons are over the sidebar's top left
    /// corner: it keeps their room free above what it holds.
    lights: bool,
    folded: bool,
    /// How wide it is open, as the user made it.
    width: f32,
    /// The side of the window it stands on: its edge is on the other.
    side: Side,
    /// Its edge is being dragged.
    resizing: bool,
    /// The address and the buttons beside it, when the layout has them here
    /// and not at the top of the window.
    address: Option<(NavButtons, AddressField)>,
    /// The downloads, beside the buttons of the address.
    downloads: Option<DownloadsButton>,
    /// The button of a version that is ready, after the downloads.
    update: Option<UpdateButton>,
    /// The extensions, after the buttons of the address.
    extensions: Option<ExtensionsButton>,
    tabs: Vec<TabFace>,
    /// The favorites, over the tabs of every space.
    favorites: Vec<TabFace>,
    /// The outlines of the tabs, with their folders and groups.
    outline: Option<Outline>,
    /// The live folders of the space shown, over the pinned tabs.
    live_folders: Vec<LiveFace>,
    /// Links dragged over the window, which land among the tabs.
    links_over: Option<LinksOver>,
    toggle: Option<SharedString>,
    new_tab: Option<SharedString>,
    /// The spaces of the window, whose marks stand at the foot.
    spaces: Option<Spaces>,
    new_space: Option<SharedString>,
    /// What it holds, in order.
    blocks: Vec<Block>,
    /// The views of mods among the buttons at its top.
    toolbar_views: Option<Entity<ModViews>>,
    /// What plays in the tabs out of view, the front first, over the
    /// spaces at the foot.
    media: Vec<MediaRow>,
    /// What has the keys while they are among the sidebar's rows and
    /// buttons: Tab goes through the buttons inside it.
    keys: Option<FocusHandle>,
    /// The row that opens a tab has the keys of the sidebar.
    new_tab_keyed: bool,
    on_intent: IntentHandler,
}

/// What the sidebar holds, as the window's layout places it: see
/// [`browser_core::layouts`].
pub enum Block {
    /// The button that folds it, the buttons of the address, the downloads.
    Toolbar,
    /// The address, when the layout has it here and not at the top.
    Address,
    /// The row that opens a tab.
    NewTab,
    /// The tabs of the space shown.
    Tabs,
    /// The marks of the spaces.
    Spaces,
    /// Room that pushes what follows to the foot.
    Spacer,
    /// Views of mods: a slot's, or the one a block names.
    Views(Entity<ModViews>),
}

impl Block {
    /// What the sidebar holds when the layout says nothing of it: the
    /// shipped layout's.
    pub fn shipped() -> Vec<Block> {
        vec![
            Block::Toolbar,
            Block::Address,
            Block::Tabs,
            Block::NewTab,
            Block::Spaces,
        ]
    }
}

/// What the list of tabs keeps from one frame to the next.
#[derive(Default)]
struct Kept {
    /// The active tab, the order of the tabs and the room the list had,
    /// when it was last drawn.
    active: Option<TabId>,
    order: Vec<TabId>,
    room: f32,
    /// How far the list is scrolled.
    scroll: ScrollHandle,
    /// The list is on its way to showing the active tab, or keeps it in
    /// sight while tabs open and close around it.
    revealing: bool,
    /// The user asked, by the pill over the list, to go back to the active
    /// tab: the next frame starts the list gliding there, as it does when
    /// they choose a tab.
    returning: bool,
    /// The edge the pill last stood at. It stays there while it fades away,
    /// once the tab is back in view and is above or below nothing.
    pill_edge: Edge,
    /// Where each row stood in its outline when the list was last drawn:
    /// one that changed folder or depth since has the rows travel.
    places: HashMap<Row, sidebar_folders::Place>,
    /// The first and last rows of the folder a carried tab was last over,
    /// for its wash to keep its corners while it fades.
    washed: Option<(Row, Row)>,
    /// The rows showed, the frame before, what letting the carried tab go
    /// would make.
    previewed: bool,
    /// The row the pointer is on.
    pointed: Option<Row>,
}

/// An edge of the list of tabs: where the active tab went when it was
/// scrolled out of view, and where the pill that brings it back stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Edge {
    #[default]
    Top,
    Bottom,
}

/// [`Fold::inset`], in the rail.
const FILL_INSET: f32 = 2.;

/// How far the sidebar is between rail and open, as its parts follow it.
#[derive(Clone, Copy)]
pub(crate) struct Fold {
    /// The width: 0 is the rail, 1 is open.
    openness: f32,
    /// The texts, which fade on their own, shorter time.
    copy: f32,
    /// How wide the sidebar is once open.
    open_width: f32,
    /// How far the row drawn is the first of a folder's card, and the last:
    /// see [`Fold::in_card`].
    ends: [f32; 2],
}

impl Fold {
    /// The sidebar open.
    pub(crate) const OPEN: Fold = Fold {
        openness: 1.,
        copy: 1.,
        open_width: WIDTH,
        ends: [0.; 2],
    };

    /// How far it is open: 0 is the rail, 1 is open.
    pub(crate) fn openness(self) -> f32 {
        self.openness
    }

    /// How far its texts are shown.
    pub(crate) fn copy(self) -> f32 {
        self.copy
    }

    /// How far a text has drifted towards its glyph.
    pub(crate) fn drift(self) -> f32 {
        tokens::MOTION_ENTER_SHIFT * (1. - self.openness)
    }

    /// The same for a row of a folder's card, as far as it is its first and
    /// its last: `ends` are from 0 to 1.
    pub(crate) fn in_card(self, ends: [f32; 2]) -> Self {
        Self { ends, ..self }
    }

    /// How far inside the row drawn its fill stands, from its top and from
    /// its bottom: at the ends of a card, inside the card. Any other row is
    /// filled whole, as close to the next as when the sidebar is open.
    pub(crate) fn fill_insets(self) -> [f32; 2] {
        self.ends.map(|end| end * self.inset())
    }

    /// How far inside its rows a folder's card stands, from the top of the
    /// first and the bottom of the last. In the rail the cards stand apart;
    /// the rows, which take the pointer, stay as they are.
    pub(crate) fn inset(self) -> f32 {
        FILL_INSET * (1. - self.openness)
    }

    /// How wide the sidebar is at this point of its folding.
    fn width(self) -> f32 {
        RAIL + (self.open_width - RAIL) * self.openness
    }
}

/// What GPUI's drag carries while the sidebar's edge is dragged.
pub struct SidebarEdge;

/// The width the user made the sidebar, `saved` in the settings, within
/// what it can be: its own when they never made it another.
pub fn chosen_width(saved: Option<u16>) -> f32 {
    saved.map_or(WIDTH, |width| {
        f32::from(width).clamp(LEAST_WIDTH, MOST_WIDTH)
    })
}

/// What the sidebar becomes when its edge is dragged `reach` pixels from
/// the window's side it stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dragged {
    /// Past the middle of the way from its least width to a rail, it folds,
    /// as it would by its button.
    Folded,
    /// Open this wide, kept between the least and the most it can be.
    Open(f32),
}

impl Dragged {
    pub fn to(reach: f32) -> Self {
        if reach < (RAIL + LEAST_WIDTH) / 2. {
            Dragged::Folded
        } else {
            Dragged::Open(reach.clamp(LEAST_WIDTH, MOST_WIDTH))
        }
    }
}

impl Sidebar {
    /// The room the sidebar takes in the window, once it has got there,
    /// `width` being how wide it is open.
    pub fn width(folded: bool, width: f32) -> f32 {
        if folded { RAIL } else { width }
    }

    /// An open sidebar that lists `tabs`.
    pub fn new(tabs: Vec<TabFace>, keymap: &Keymap, on_intent: IntentHandler) -> Self {
        Self {
            under_top_bar: false,
            floating: false,
            page_span: (0., 0.),
            lights: false,
            folded: false,
            width: WIDTH,
            side: Side::Left,
            resizing: false,
            address: None,
            downloads: None,
            update: None,
            extensions: None,
            tabs,
            favorites: Vec::new(),
            outline: None,
            live_folders: Vec::new(),
            links_over: None,
            toggle: shortcut(keymap, Command::ToggleSidebar),
            new_tab: shortcut(keymap, Command::NewTab),
            spaces: None,
            new_space: shortcut(keymap, Command::NewSpace),
            blocks: Block::shipped(),
            toolbar_views: None,
            media: Vec::new(),
            keys: None,
            new_tab_keyed: false,
            on_intent,
        }
    }

    /// What has the keys while they are in the sidebar, and whether the
    /// row that opens a tab is the row they are on: see
    /// [`crate::sidebar_keys`].
    pub fn keys(mut self, keys: FocusHandle, new_tab_keyed: bool) -> Self {
        self.keys = Some(keys);
        self.new_tab_keyed = new_tab_keyed;
        self
    }

    /// What the sidebar holds, in order, as the layout places it.
    pub fn blocks(mut self, blocks: Vec<Block>) -> Self {
        self.blocks = blocks;
        self
    }

    /// The views of mods among the buttons at its top: see
    /// [`crate::mod_view`].
    pub fn toolbar_views(mut self, views: Option<Entity<ModViews>>) -> Self {
        self.toolbar_views = views;
        self
    }

    pub fn media(mut self, media: Vec<MediaRow>) -> Self {
        self.media = media;
        self
    }

    pub fn folded(mut self, folded: bool) -> Self {
        self.folded = folded;
        self
    }

    /// How wide it is open, on which side of the window, and whether its
    /// edge is being dragged.
    pub fn sized(mut self, width: f32, side: Side, resizing: bool) -> Self {
        self.width = width;
        self.side = side;
        self.resizing = resizing;
        self
    }

    /// A bar runs above the sidebar: it keeps no room of its own at the top.
    pub fn under_top_bar(mut self, under: bool) -> Self {
        self.under_top_bar = under;
        self
    }

    /// It lies over the page, as a card with its own edge: its corners
    /// are rounded as the card's, and the room above its first row and
    /// below its last is as wide as the room beside the buttons there,
    /// which the rail centres, so that they sit as far from each edge of the
    /// card's corners.
    pub fn floating(mut self, floating: bool) -> Self {
        self.floating = floating;
        self
    }

    /// The page beside it starts `top` below the sidebar's top and ends
    /// `bottom` above its foot.
    pub fn page_span(mut self, top: f32, bottom: f32) -> Self {
        self.page_span = (top, bottom);
        self
    }

    /// The system draws its own window buttons over the sidebar's top left
    /// corner: the sidebar keeps their room free above what it holds.
    pub fn lights(mut self, lights: bool) -> Self {
        self.lights = lights;
        self
    }

    /// The room the sidebar takes in the window at this moment, on its way
    /// between rail and open: for what is laid out against it and is not
    /// beside it in the layout.
    pub fn width_now(folded: bool, width: f32, window: &mut Window, cx: &mut App) -> f32 {
        let openness = motion::follow(
            "sidebar-openness-seen-from-outside",
            if folded { 0. } else { 1. },
            Timing::MOVE,
            window,
            cx,
        );
        RAIL + (width - RAIL) * openness
    }

    /// Has the sidebar hold the address, over its tabs.
    pub fn address(mut self, navigation: NavButtons, field: AddressField) -> Self {
        self.address = Some((navigation, field));
        self
    }

    /// Has the sidebar hold the extensions, after the buttons of the
    /// address.
    pub fn extensions(mut self, extensions: Option<ExtensionsButton>) -> Self {
        self.extensions = extensions;
        self
    }

    /// Has the sidebar hold the downloads, beside the buttons of the address.
    pub fn downloads(mut self, downloads: Option<DownloadsButton>) -> Self {
        self.downloads = downloads;
        self
    }

    /// Has the sidebar hold the button of a version that is ready, after
    /// the downloads.
    pub fn update(mut self, update: Option<UpdateButton>) -> Self {
        self.update = update;
        self
    }

    /// The outlines of the tabs, with their folders and groups: without
    /// them, the tabs are listed as they come, the pinned ones first.
    pub fn outline(mut self, outline: Outline) -> Self {
        self.outline = Some(outline);
        self
    }

    /// The live folders, shown over the pinned tabs: see
    /// [`crate::sidebar_live`].
    pub fn live_folders(mut self, folders: Vec<LiveFace>) -> Self {
        self.live_folders = folders;
        self
    }

    /// The favorites, shown over the tabs: see [`crate::favorites_grid`].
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

impl RenderOnce for Sidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            under_top_bar,
            floating,
            page_span,
            lights,
            folded,
            width,
            side,
            resizing,
            address,
            downloads,
            update,
            extensions,
            tabs,
            favorites,
            outline,
            live_folders,
            links_over,
            toggle,
            new_tab,
            spaces,
            new_space,
            blocks,
            toolbar_views,
            media,
            keys,
            new_tab_keyed,
            on_intent,
        } = self;
        let run = |command: Command| {
            let on_intent = on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(command), window, cx)
            }
        };

        let open = if folded { 0. } else { 1. };
        let fold = Fold {
            openness: motion::follow("sidebar-openness", open, Timing::MOVE, window, cx),
            copy: motion::follow("sidebar-copy", open, Timing::BASE, window, cx),
            open_width: width,
            ends: [0.; 2],
        };
        // What the sidebar holds is as wide as the open sidebar's inside.
        let inside = width - 2. * PADDING;
        let (navigation, field) = address.unzip();
        // The pinned extensions have the room the row of the tools leaves:
        // that of the fold button, the address's, the extensions', the
        // downloads' and a version's that is ready.
        let extensions = extensions.map(|extensions| {
            let taken = TOOL_INSET
                + TOOL
                + navigation.as_ref().map_or(0., |_| navigation::WIDTH)
                + (TOOL + navigation::GAP)
                    * (1.
                        + f32::from(u8::from(downloads.is_some()))
                        + f32::from(u8::from(update.is_some())));
            let room = ((inside - taken) / (TOOL + navigation::GAP)).max(0.);
            extensions.room(room as usize)
        });

        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(ROW_HEIGHT))
            .pl(px(TOOL_INSET))
            .child(
                tool("toggle-sidebar", IconName::SidebarSimple)
                    .tooltip("Toggle sidebar", toggle)
                    .on_click(run(Command::ToggleSidebar)),
            )
            // The space between the buttons moves the window, as a title bar does.
            .child(window_controls::handle().flex_1().h_full())
            .children(toolbar_views.filter(|_| fold.copy > 0.).map(|views| {
                div()
                    .flex_none()
                    .mr(px(navigation::GAP))
                    .opacity(fold.copy)
                    .child(views)
            }))
            .children(
                navigation
                    .filter(|_| fold.copy > 0.)
                    .map(|navigation| navigation.opacity(fold.copy)),
            )
            .children(extensions.filter(|_| fold.copy > 0.).map(|extensions| {
                div()
                    .flex_none()
                    .ml(px(navigation::GAP))
                    .child(extensions.opacity(fold.copy))
            }))
            .children(downloads.filter(|_| fold.copy > 0.).map(|downloads| {
                div()
                    .flex_none()
                    .ml(px(navigation::GAP))
                    .child(downloads.opacity(fold.copy))
            }))
            .children(update.filter(|_| fold.copy > 0.).map(|update| {
                div()
                    .flex_none()
                    .ml(px(navigation::GAP))
                    .child(update.opacity(fold.copy))
            }));
        let field = field.map(|field| {
            div()
                .flex_none()
                .child(field.folding(fold.copy, fold.drift()))
        });

        let clear = faded(colors.hover, 0.);
        let new_tab_row = row_on(
            "new-tab",
            Some(row_fill(clear, Some(colors.hover_2), None, fold)),
            Icon::new(IconName::Plus).size(px(GLYPH)),
            "New tab".into(),
            fold,
        )
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.ink_2)
        .when_some(new_tab.filter(|_| fold.copy > 0.), |row, keys| {
            row.child(
                div()
                    .flex_none()
                    .opacity(fold.copy)
                    // Keycaps, as the command bar and the new tab page
                    // show the keys.
                    .child(Kbd::new(keys)),
            )
        })
        .when(new_tab_keyed, |row| row.child(row_ring(fold, cx)))
        .on_click(run(Command::NewTab));

        // Every pinned tab of the space, those a closed folder holds too.
        let pinned_tabs = tabs.iter().filter(|tab| tab.pinned).count();
        let under_menu = tabs.iter().any(|tab| tab.under_menu);
        // Carried, a folder is a row alone: what it holds goes with it, and
        // is back in it once it is let go.
        let carried_folder = tab_drag::carried_folder(window, cx);
        let outline = match carried_folder {
            Some(folder) => outline.map(|outline| outline.carrying(folder)),
            None => outline,
        };
        let items = sidebar_folders::items(tabs, outline.as_ref(), under_menu);
        // The order the rows are in, which a drag changes only when its tab
        // is let go, and that of the tabs among them.
        let rows_in_order: Vec<Row> = items.iter().map(Item::row).collect();
        let order: Vec<TabId> = items
            .iter()
            .filter_map(|item| item.tab())
            .map(|tab| tab.id)
            .collect();
        let pinned_rows = items.iter().filter(|item| item.pinned()).count();
        let grouped = outline.as_ref().is_some_and(Outline::has_groups);
        // Among groups, links land by where the rows' tabs are.
        let link_positions = match grouped {
            true => sidebar_folders::link_positions(&items[pinned_rows..], pinned_tabs),
            false => Vec::new(),
        };
        let splits = split_rows(items.iter().map(|item| {
            item.tab()
                .map_or((None, false), |face| (face.split, face.split_room))
        }));
        let closed_to_folders = {
            let rows: Vec<Row> = rows_in_order[pinned_rows..].to_vec();
            let depths: Vec<usize> = items[pinned_rows..].iter().map(Item::depth).collect();
            sidebar_folders::regions(&rows, &depths)
                .into_iter()
                .map(|(first, last, _)| SplitRows {
                    first: pinned_rows + first,
                    count: last - first + 1,
                    room: false,
                })
                .collect()
        };
        // A row let go with those of the other kind is pinned there, or
        // unpinned, but for a private tab, never pinned, and a folder with
        // no tab, which makes no group. Without its outline, the list has
        // no place for it there.
        let crossing: Vec<Row> = match outline.is_some() {
            true => items
                .iter()
                .filter(|item| match item {
                    Item::Tab { face, .. } => !face.private,
                    Item::Folder(folder) => folder.tabs > 0,
                    Item::Ghost { .. } => false,
                })
                .map(Item::row)
                .collect(),
            false => Vec::new(),
        };
        // Each space has its own list: going to another changes all of it.
        // Two fingers swiped sideways move it to the space beside, and
        // whatever else goes to a space, a mark clicked, a key or a menu,
        // moves it there as the fingers let go would.
        let swipe = spaces
            .as_ref()
            .filter(|spaces| spaces.switcher)
            .map(|spaces| {
                space_swipe::swiping(
                    "sidebar-swipe",
                    spaces,
                    fold.width() - 2. * PADDING,
                    on_intent.clone(),
                    window,
                    cx,
                )
            });
        let (look, aimed, reach, catcher) = match swipe {
            Some(swipe) => (
                swipe.look,
                swipe.aimed,
                Some(swipe.reach),
                Some(swipe.catcher),
            ),
            None => (None, None, None, None),
        };
        let look = look.unwrap_or(space_swipe::Look::STILL);
        let keyed = |key: &'static str| match &spaces {
            Some(spaces) => space_bar::keyed(key, spaces),
            None => key.into(),
        };
        // A tab let go onto another lands where the rows showed it would:
        // what that makes is there at once, in the place of what showed it.
        let carrying_now = tab_drag::in_progress(window, cx);
        let carrying = window.use_keyed_state(keyed("sidebar-carrying"), cx, |_, _| (false, None));
        // What a folder let go holds comes back as when it opens.
        let (was_carrying, was_folder) = *carrying.read(cx);
        let let_go = was_carrying && !carrying_now && was_folder.is_none();
        carrying.update(cx, |carrying, _| *carrying = (carrying_now, carried_folder));
        let arriving = Timing::REVEAL.unless(let_go);
        // A folder that opens reveals what it holds, and one that closes
        // folds it away, as tabs that open and close come and go.
        let mut tabs = motion::presence(
            keyed("tabs-present"),
            items.into_iter().map(|item| (item.row(), item)).collect(),
            arriving,
            window,
            cx,
        );
        // What comes or goes together, a folder's rows as it opens or
        // closes, does so as one wipe through them.
        motion::as_one(&mut tabs);
        let settled = tabs.iter().all(|tab| tab.presence == 1.);
        let active = tabs
            .iter()
            .filter(|row| !row.leaving)
            .filter_map(|row| row.item.tab())
            .find(|tab| tab.active)
            .map(|tab| tab.id);

        // The list scrolls to show the active tab when that tab or the room
        // changes, or when the tab is moved, and not otherwise: the user may
        // have scrolled away from it. It glides there when the user chose
        // the tab, and while tabs open or close it stays on the tab frame by
        // frame.
        let kept = window.use_keyed_state(keyed("sidebar-kept"), cx, |_, _| Kept::default());
        // The user asking to go back to it by the pill over the list is
        // as if they chose it again.
        let (chosen, returning, revealing, scroll, pill_edge) = {
            let kept = kept.read(cx);
            // The active tab may be out of the list with a folder carried:
            // the list stays where it is, then and once it is back.
            let another = carried_folder.is_none() && kept.active != active;
            let moved = carried_folder.is_none()
                && active.is_some_and(|tab| moved(&kept.order, &order, tab));
            let room = f32::from(kept.scroll.bounds().size.height);
            (
                another && kept.active.is_some(),
                kept.returning,
                kept.revealing || kept.returning || another || moved || kept.room != room,
                kept.scroll.clone(),
                kept.pill_edge,
            )
        };

        // A tab that is dragged is drawn where it would land among those of
        // its kind, and the others where that leaves them.
        let slots = Slots {
            axis: Axis::Vertical,
            scroll: scroll.clone(),
            groups: groups(pinned_rows, rows_in_order.len() - pinned_rows),
            // Links that land first among the others open after every
            // pinned tab.
            others_from: pinned_tabs,
            link_positions,
            // A tab let go onto a pinned row makes a folder of the two, or
            // goes into that folder; onto another, it makes a group, or
            // goes into that group.
            onto: match outline.is_some() {
                true => vec![0, 1],
                false => Vec::new(),
            },
            // A tab let go among the rows of a split goes in it, and one
            // of a split let go out of them leaves it.
            splits,
            closed_to_folders,
            crossing,
        };
        let drag = TabDrag::of("sidebar-drag", &rows_in_order, &slots, window, cx);
        link_drop::keep_list(&slots);
        let link_line = links_over.as_ref().and_then(|links| {
            let landing = slots.link_landing(links.pointer)?;
            // The list reaches into the sidebar's padding: the rows do not.
            let breadth = f32::from(scroll.bounds().size.width) - 2. * PADDING;
            Some(tab_drag::link_line(
                Axis::Vertical,
                landing.along,
                ROW_GAP,
                breadth,
                links.drag,
                window,
                cx,
            ))
        });
        // The tabs of each split, in their order, for a split carried whole
        // to be drawn whole under the pointer.
        let splits = split_faces(tabs.iter().filter_map(|row| row.item.tab()));
        // The others of a split carried whole by one of its tabs go with it.
        let whole_along: Vec<TabId> = drag
            .carries_whole_split()
            .and_then(|tab| splits.get(&tab))
            .map(|faces| faces.iter().map(|face| face.id).collect())
            .unwrap_or_default();
        drag.arrange(&mut tabs, |row| !row.leaving);
        if let Some(across) = drag.crosses() {
            for row in tabs.iter_mut().filter(|row| row.item.row() == across) {
                row.item.cross();
            }
        }
        // A tab picked with others, carried, takes them along.
        let carrying_picked = tabs
            .iter()
            .filter_map(|row| row.item.tab())
            .any(|tab| tab.picked && drag.carries(tab.id));
        // The row a carried tab would be let go onto.
        let onto = drag.onto().and_then(|row| rows_in_order.get(row).copied());
        // A tab carried over the middle of a row shows what letting it go
        // there makes: the folder or the group, its heading before the row
        // it is made of, that row a level in, and the carried tab's place
        // after it; or the folder it joins, its place at its end. The words
        // that said so stood under the carried tab, where they could not be
        // read.
        let carried_at = tabs.iter().position(|row| {
            !row.leaving
                && match row.item.row() {
                    Row::Tab(tab) => drag.carries(tab),
                    Row::Folder(folder) => drag.carries_folder(folder),
                }
        });
        // Passing over rows, only the row a tab would be let go onto is
        // washed, and nothing moves: the preview opens once the pointer has
        // rested on that row's middle for a moment.
        let resting = window.use_keyed_state(keyed("sidebar-onto-since"), cx, |_, _| None);
        let now = std::time::Instant::now();
        let since = match (onto, *resting.read(cx)) {
            (Some(row), Some((was, at))) if was == row => Some(at),
            (Some(_), _) => Some(now),
            (None, _) => None,
        };
        resting.update(cx, |resting, _| *resting = onto.zip(since));
        let rested = since.is_some_and(|at| now.duration_since(at) >= sidebar_folders::REST);
        if onto.is_some() && !rested {
            window.request_animation_frame();
        }
        let preview = carried_at
            .zip(onto.filter(|_| rested))
            .and_then(|(carried_at, target)| {
                let rows: Vec<(Row, usize, bool)> = tabs
                    .iter()
                    .enumerate()
                    .filter(|(at, row)| *at != carried_at && !row.leaving)
                    .map(|(_, row)| (row.item.row(), row.item.depth(), row.item.pinned()))
                    .collect();
                sidebar_folders::preview(&rows, target)
            });
        let carried_row = carried_at.map(|at| tabs[at].item.row());
        cx.set_global(Previewing(preview.is_some()));
        if let (Some(plan), Some(carried_at)) = (preview, carried_at) {
            let mut carried = tabs.remove(carried_at);
            match &mut carried.item {
                Item::Tab { depth, .. } | Item::Ghost { depth, .. } => *depth = plan.depth,
                Item::Folder(folder) => folder.depth = plan.depth,
            }
            for row in &mut tabs {
                if Some(row.item.row()) == plan.deeper
                    && let Item::Tab { depth, .. } = &mut row.item
                {
                    *depth += 1;
                }
            }
            let at = tabs
                .iter()
                .position(|row| row.item.row() == plan.beside)
                .map_or(tabs.len(), |at| if plan.before { at } else { at + 1 });
            tabs.insert(at, carried);
        }
        // The heading of what it would make comes and goes as a row does,
        // right before the carried tab; let go, it is there at once as the
        // folder made.
        let ghost_kept = window.use_keyed_state(keyed("sidebar-ghost-before"), cx, |_, _| None);
        let ghost = motion::presence(
            keyed("sidebar-ghost"),
            preview
                .and_then(|plan| plan.ghost.zip(carried_row))
                .map(|(depth, carried)| {
                    let pinned = tabs
                        .iter()
                        .find(|row| row.item.row() == carried)
                        .is_some_and(|row| row.item.pinned());
                    (sidebar_folders::ghost_id(), Item::Ghost { depth, pinned })
                })
                .into_iter()
                .collect(),
            // Its room is there at once, pushing nothing as the carried
            // tab's row takes the place it is held at; it fades in.
            Timing::NONE,
            window,
            cx,
        );
        let ghost_before = preview
            .and_then(|plan| plan.ghost)
            .and(carried_row)
            .or(*ghost_kept.read(cx));
        ghost_kept.update(cx, |kept, _| *kept = ghost_before);
        for ghost in ghost {
            let at = ghost_before
                .and_then(|before| tabs.iter().position(|row| row.item.row() == before));
            if let Some(at) = at {
                tabs.insert(at, ghost);
            }
        }

        // Where each tab's row is in the list: the rows have one height, so
        // no frame is needed to measure them.
        let drawn: Vec<(bool, f32)> = tabs
            .iter()
            .map(|row| (row.item.pinned(), row.presence))
            .collect();
        let Rows { tops, rule } = rows(&drawn);
        // A tab that joined a folder or a group, or left one, travels to
        // its place and its level, and so do the rows that make room for
        // it: from where each settled before, among the rows that were
        // there, to where it settles now. The rows that come or go take
        // their room as they do.
        let places: Vec<(Row, sidebar_folders::Place)> = tabs
            .iter()
            .map(|row| row.item.row())
            .zip(sidebar_folders::places(tabs.iter().map(|row| &row.item)))
            .collect();
        let regrouped = {
            let staying: Vec<(Row, sidebar_folders::Place)> = places
                .iter()
                .zip(&tabs)
                .filter(|(_, row)| !row.leaving)
                .map(|(place, _)| *place)
                .collect();
            sidebar_folders::regrouped(&kept.read(cx).places, &staying)
        };
        let level_timing = if regrouped {
            Timing::MOVE
        } else {
            Timing::NONE
        };
        // A drag moves the rows itself where it lands them.
        let along_timing = level_timing.unless(drag.is_travelling());
        let settled_tops = settled_places(&tabs, rule.map(|(row, _)| row));
        // The frame the rows start or stop showing what letting the carried
        // tab go would make.
        let preview_turned = preview.is_some() != kept.read(cx).previewed;
        // What a carried tab would be let go into is washed whole: its
        // first row and its last.
        let washed = match (preview, onto) {
            (Some(plan), _) => {
                carried_row.map(|carried| (plan.first, plan.last.unwrap_or(carried)))
            }
            // Before it opens, the row alone, or the folder whole.
            (None, Some(target)) => {
                let rows: Vec<Row> = tabs.iter().map(|row| row.item.row()).collect();
                let depths: Vec<usize> = tabs.iter().map(|row| row.item.depth()).collect();
                let at = rows.iter().position(|row| *row == target);
                at.map(|at| {
                    let held = match target {
                        Row::Folder(_) => depths[at + 1..]
                            .iter()
                            .take_while(|below| **below > depths[at])
                            .count(),
                        Row::Tab(_) => 0,
                    };
                    (target, rows[at + held])
                })
            }
            (None, None) => None,
        };
        let washed = washed.or_else(|| kept.read(cx).washed);
        // Where each row is drawn, this frame: see `drawn_at` below.
        let mut drawn_at: Vec<(Row, f32, f32)> = Vec::new();
        // The folder the pointer is on is shown whole, as a card: its row
        // and what it lists. In the rail, every folder at the top is, the
        // only mark of what it holds there.
        let row_keys: Vec<Row> = places.iter().map(|(row, _)| *row).collect();
        let depths: Vec<usize> = places.iter().map(|(_, place)| place.depth).collect();
        let regions = sidebar_folders::regions(&row_keys, &depths);
        let pointed = kept.read(cx).pointed;
        // While something is carried over the rows, no folder is shown.
        let hovers = !drag.is_on() && links_over.is_none();
        let card_region = pointed
            .filter(|_| hovers)
            .and_then(|row| row_keys.iter().position(|each| *each == row))
            .and_then(|at| sidebar_folders::innermost(&regions, at));
        // The folders shown as cards, each by its first row and its last:
        // those of the rail, and the one under the pointer with what it
        // lists. Each fades by itself, one out as the next comes in. A
        // folder that lists nothing is a row as another under the pointer.
        let cards: Vec<(Row, Row, f32)> = regions
            .iter()
            .map(|(first, last, depth)| {
                let (row, end) = (row_keys[*first], row_keys[*last]);
                let key = match row {
                    Row::Folder(folder) => folder.as_u64(),
                    Row::Tab(tab) => tab.as_u64(),
                };
                let hovered = first < last && card_region == Some((*first, *last));
                let shown = motion::follow(
                    ElementId::NamedInteger("folder-card-shown".into(), key),
                    if hovered { 1. } else { 0. },
                    Timing::BASE,
                    window,
                    cx,
                ) * fold.copy();
                let rail = if *depth == 0 { 1. - fold.copy() } else { 0. };
                (row, end, shown.max(rail))
            })
            .collect();
        // The rows at the ends of the cards of the rail.
        let shares: Vec<f32> = drawn.iter().map(|(_, presence)| *presence).collect();
        let mut card_ends = vec![[0.; 2]; tabs.len()];
        for (first, last, _) in regions.iter().filter(|(.., depth)| *depth == 0) {
            let ends = sidebar_folders::card_ends(&shares[*first..=*last]);
            card_ends[*first..=*last].copy_from_slice(&ends);
        }
        // Where the rows end, the one that opens a tab among them: the
        // sidebar's menu is asked for past it.
        let rows_end = tops
            .last()
            .zip(drawn.last())
            .map_or(0., |(top, (_, presence))| top + PITCH * presence);
        let last = tabs.len().saturating_sub(1);
        let active_row = tabs
            .iter()
            .zip(&tops)
            .enumerate()
            .find(|(_, (row, _))| row.item.tab().is_some_and(|tab| tab.active) && !row.leaving);
        let place = active_row.map(|(row, (tab, top))| {
            // The last tab brings the row under it along: the list is
            // then at its end, where it reads as whole.
            let under = if row == last { PITCH } else { 0. };
            (*top, ROW_HEIGHT * tab.presence + under)
        });
        // The room is known once the list was drawn: until then the tab
        // waits to be shown.
        let room = f32::from(scroll.bounds().size.height);
        let scrolled = -f32::from(scroll.offset().y);
        let showing = match place {
            Some((top, height)) if revealing && room > 0. => {
                scroll_showing(top, height, room, scrolled)
            }
            _ => scrolled,
        };
        let glide = if (chosen || returning) && settled {
            Timing::GLIDE
        } else {
            Timing::NONE
        };
        let scrolled = motion::follow("sidebar-scroll", showing, glide, window, cx);
        scroll.set_offset(point(px(0.), px(-scrolled)));
        kept.update(cx, |kept, _| {
            if carried_folder.is_none() {
                kept.active = active;
                kept.order = order;
            }
            kept.room = room;
            kept.revealing = revealing && (room <= 0. || scrolled != showing || !settled);
            kept.returning = false;
        });

        // When the user has scrolled the active tab out of view, a pill
        // stands over the edge of the list it went past, with the tab's icon
        // and an arrow that way: a click on it glides the list back to the
        // tab, as choosing the tab would. It is not there while the list
        // shows the tab by itself, which it is about to, nor while a tab or
        // a link is carried over the list, when the edges scroll it. It
        // comes as a popover does, and goes back the way it came, faster:
        // it travels on the curve of what enters and leaves, while it fades
        // on that of opacity, which the other leaves nearly whole in its
        // first frames.
        let away = active_row
            .filter(|_| {
                room > 0.
                    && !revealing
                    && scrolled == showing
                    && !drag.is_on()
                    && links_over.is_none()
            })
            .and_then(|(_, (row, top))| {
                out_of_view(*top, ROW_HEIGHT * row.presence, scrolled, room)
            });
        let pill_edge = away.unwrap_or(pill_edge);
        kept.update(cx, |kept, _| kept.pill_edge = pill_edge);
        let pill_target = if away.is_some() { 1. } else { 0. };
        let pill_shown = motion::follow_from(
            keyed("active-tab-pill-shown"),
            0.,
            pill_target,
            if away.is_some() {
                Timing::POPUP
            } else {
                Timing::BASE_OUT
            },
            window,
            cx,
        );
        let pill_fade = motion::follow_from(
            keyed("active-tab-pill-fade"),
            0.,
            pill_target,
            Timing::BASE,
            window,
            cx,
        );
        let pill = (pill_shown > 0. || pill_fade > 0.).then(|| {
            // The tab's icon is drawn under an id of its own: the same tab's
            // row draws it too, and each keeps how far its loading shows.
            let icon = active_row
                .and_then(|(_, (row, _))| row.item.tab())
                .filter(|_| fold.copy > 0.)
                .map(|tab| {
                    window
                        .with_id("active-tab-pill", |window| tab.icon(GLYPH, window, cx))
                        .into_any_element()
                });
            let shown = PillShown {
                along: pill_shown,
                fade: pill_fade,
            };
            back_pill(icon, pill_edge, shown, fold, kept.clone(), window, cx)
        });

        // While the list is still, a row far out of view takes its room with
        // nothing in it: with hundreds of tabs, drawing every row made each
        // frame several times longer. While rows come, go or are carried, and
        // while the list glides, every row is drawn, for none to be caught
        // still when it comes into view.
        let still =
            settled && !revealing && scrolled == showing && !drag.is_on() && links_over.is_none();
        let view = still.then_some(View { scrolled, room });

        let leaving_rows: Vec<bool> = tabs.iter().map(|row| row.leaving).collect();
        let mut list = GlideList::new("tab-list", px(ROW_HEIGHT))
            .joined(GLIDE)
            .gap(px(ROW_GAP))
            .radius(px(ROW_RADIUS));
        for (row, (item, top)) in tabs.into_iter().zip(tops).enumerate() {
            // The hairline between the pinned tabs and the others.
            if let Some((_, share)) = rule.filter(|(ruled, _)| *ruled == row) {
                list = list.rule_present(share);
            }
            let key = |part: &'static str| match item.item.row() {
                Row::Tab(tab) => ElementId::NamedInteger(part.into(), tab.as_u64()),
                Row::Folder(folder) => {
                    ElementId::NamedInteger(format!("folder-{part}").into(), folder.as_u64())
                }
            };
            let slot = key("tab-slot");
            let fold = fold.in_card(card_ends[row]);
            let presence = item.presence;
            // How far from its place the row is, while a drag has the rows
            // travel to theirs, or while they travel to another folder.
            let this_row = item.item.row();
            let settled_top = settled_tops[row];
            let depth = item.item.depth();
            // The carried tab's row is where the tab is held as the rows
            // start or stop showing what letting it go makes, and its place
            // where it was as they stop: it does not travel there while the
            // tab under the pointer fades.
            let still = carried_row == Some(this_row) && (preview.is_some() || preview_turned);
            // In the preview, the carried tab's row fades in where the tab
            // under the pointer fades out, and so does the heading.
            let fades_in = motion::follow_from(
                key("tab-in-preview"),
                0.,
                if preview.is_some() { 1. } else { 0. },
                Timing::FAST,
                window,
                cx,
            );
            let fades_in = match &item.item {
                Item::Ghost { .. } => fades_in,
                _ if carried_row == Some(this_row) && preview.is_some() => fades_in,
                _ => 1.,
            };
            let (offset, along, level) = if still {
                motion::follow(key("tab-settled"), settled_top, Timing::NONE, window, cx);
                motion::follow(key("tab-place"), top, Timing::NONE, window, cx);
                let level =
                    motion::follow(key("tab-level"), depth as f32, Timing::NONE, window, cx);
                (0., 0., level)
            } else {
                let along =
                    motion::follow(key("tab-settled"), settled_top, along_timing, window, cx)
                        - settled_top;
                let offset = drag.offset(key("tab-place"), top, window, cx) + along;
                // The level it is drawn at, on its way to another.
                let level =
                    motion::follow(key("tab-level"), depth as f32, level_timing, window, cx);
                (offset, along, level)
            };
            // Where it is drawn this frame, for the cards of folders behind
            // the rows to run from the first of theirs to the last.
            drawn_at.push((this_row, top + offset, ROW_HEIGHT * presence));
            let is_onto = Onto {
                now: false,
                says: "",
            };
            let point = {
                let kept = kept.clone();
                move |hovered: &bool, _: &mut Window, cx: &mut App| {
                    kept.update(cx, |kept, cx| {
                        if *hovered {
                            kept.pointed = Some(this_row);
                        } else if kept.pointed == Some(this_row) {
                            kept.pointed = None;
                        }
                        cx.notify();
                    });
                }
            };
            let zone = key("tab-card-zone");
            let landing = key("tab-landing");
            let Present {
                item,
                presence: shown,
                leaving,
            } = item;
            let row = match item {
                _ if view.is_some_and(|view| !view.is_near(top)) => div().into_any_element(),
                // Its place stands in the split it would go in.
                // Over the middle of a row, it is drawn in its place in what
                // letting it go makes, as a row of it: see `preview`.
                Item::Tab { face, .. } if drag.carries(face.id) && preview.is_none() => {
                    let end = drag.split_end(Row::Tab(face.id), None);
                    let place = landing_place(face.key("tab-landing"), end, fold, cx);
                    in_split(place, end, fold, cx).into_any_element()
                }
                Item::Folder(folder) if drag.carries_folder(folder.id) && preview.is_none() => {
                    landing_place(landing, None, fold, cx).into_any_element()
                }
                Item::Ghost { pinned, .. } => sidebar_folders::ghost_row(pinned, level, fold, cx),
                Item::Tab { mut face, .. } => {
                    // While a tab is carried, the rows of a split close up
                    // on its place, or open to take it in.
                    face.split = drag.split_end(Row::Tab(face.id), face.split);
                    face.carried_along = (carrying_picked && face.picked)
                        || (whole_along.contains(&face.id) && !drag.carries(face.id));
                    let mates = splits.get(&face.id).cloned();
                    let tab = Present {
                        item: face,
                        presence: shown,
                        leaving,
                    };
                    let around = Around {
                        onto: is_onto,
                        mates,
                        // A tab a folder holds is a level further in.
                        indent: sidebar_folders::indent(level, fold),
                    };
                    tab_row(tab, around, fold, &drag, on_intent.clone(), window, cx)
                }
                Item::Folder(folder) => {
                    let folder = Present {
                        item: folder,
                        presence: shown,
                        leaving,
                    };
                    sidebar_folders::folder_row(
                        folder,
                        sidebar_folders::Around {
                            level,
                            onto: is_onto,
                            drag: &drag,
                        },
                        fold,
                        on_intent.clone(),
                        window,
                        cx,
                    )
                }
            };
            // A row travelling to another folder passes over others: it is
            // filled as the sidebar is, for its title to cover theirs.
            let row = div()
                .relative()
                .top(px(offset))
                .when(along.abs() > 0.5, |row| {
                    row.rounded(px(ROW_RADIUS)).bg(crate::material::canvas(cx))
                })
                .when(fades_in < 1., |row| row.opacity(fades_in))
                .child(row);
            // The gap under a row is the row's for the pointer, as it is for
            // the highlight: from row to row, a card stays.
            let row = div().id(zone).h_full().on_hover(point).child(row);
            list = list
                .row_present(slot, row, presence)
                .highlight_within(fold.fill_insets().map(px));
        }
        // The cards of folders, each one shape behind the rows, so that no
        // two layers of a fill add up where rows meet or pass each other:
        // the folder a carried tab would be let go into, washed with the
        // accent; the folder under the pointer, and in the rail each folder
        // at the top, in fndn's inset.
        let span = |(first, last): (Row, Row)| -> Option<(f32, f32)> {
            let at = |row: Row| drawn_at.iter().position(|(each, ..)| *each == row);
            let (a, b) = (at(first)?, at(last)?);
            let rows = &drawn_at[a.min(b)..=a.max(b)];
            let top = rows.iter().map(|(_, top, _)| *top).fold(f32::MAX, f32::min);
            let bottom = rows
                .iter()
                .map(|(_, top, height)| top + height)
                .fold(f32::MIN, f32::max);
            (bottom > top).then_some((top, bottom))
        };
        // It comes as the pointer rests on what it would wash, and goes at
        // once as the pointer leaves it: the rows are back where they were,
        // and a wash fading there would lie on others.
        let wash_shown = motion::follow(
            keyed("sidebar-wash"),
            if onto.is_some() { 1. } else { 0. },
            Timing::FAST.unless(onto.is_none()),
            window,
            cx,
        );
        let mut layers: Vec<AnyElement> = cards
            .iter()
            .filter_map(|&(first, last, shown)| {
                let (top, bottom) = span((first, last))?;
                let inset = fold.inset();
                sidebar_folders::folder_card(shown, top + inset, bottom - inset, cx)
            })
            .collect();
        layers.extend(washed.and_then(span).and_then(|(top, bottom)| {
            let inset = fold.inset();
            sidebar_folders::card_layer(
                sidebar_folders::wash_fill(cx),
                wash_shown,
                top + inset,
                bottom - inset,
            )
        }));
        // Kept once the tab has left it, for its wash to fade with its
        // corners: a wash that has faded draws nothing.
        kept.update(cx, |kept, _| {
            kept.previewed = preview.is_some();
            kept.washed = washed;
            kept.places = places
                .into_iter()
                .zip(&leaving_rows)
                .filter(|(_, leaving)| !**leaving)
                .map(|(place, _)| place)
                .collect();
        });
        // The row that opens a tab directly after the tabs is the last of
        // their list; elsewhere it is a row of its own.
        let tabs_at = blocks.iter().position(|block| matches!(block, Block::Tabs));
        let new_tab_in_list =
            tabs_at.is_some_and(|at| matches!(blocks.get(at + 1), Some(Block::NewTab)));
        let mut new_tab_row = Some(new_tab_row);
        let list = match new_tab_row.take_if(|_| new_tab_in_list) {
            Some(new_tab_row) => list.row("new-tab-slot", new_tab_row),
            None => list,
        };
        // Room that pushes what follows to the foot leaves the list only
        // the room its tabs need.
        let spaced = blocks.iter().any(|block| matches!(block, Block::Spacer));
        let rows_end = rows_end + if new_tab_in_list { PITCH } else { 0. };
        // Past the rows, the other button asks for the sidebar's menu.
        let beside_rows = {
            let (scroll, on_intent) = (scroll.clone(), on_intent.clone());
            move |at: Point<Pixels>, window: &mut Window, cx: &mut App| {
                let list = scroll.bounds();
                let along = f32::from(at.y - list.top() - scroll.offset().y);
                if along >= rows_end {
                    on_intent(Intent::OpenSidebarMenu(at), window, cx);
                }
            }
        };
        let list = drag.landing_on(
            div()
                .id("tabs")
                .map(|list| match spaced {
                    true => list.flex_initial(),
                    false => list.flex_1(),
                })
                .min_h_0()
                // A list that scrolls down is clipped at its sides as well:
                // it reaches to the sidebar's edges, its rows where they
                // were, for tabs a swipe moves sideways to go out of sight
                // under the edges rather than at a line within.
                .mx(px(-PADDING))
                .px(px(PADDING))
                // And to past the edge of a folder's card at its ends.
                .my(px(-sidebar_folders::CARD_EDGE))
                .py(px(sidebar_folders::CARD_EDGE))
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .relative()
                .map(|list| context_menu::asking(list, under_menu, beside_rows))
                .child(
                    div()
                        .relative()
                        .left(px(look.shift))
                        .opacity(look.fade)
                        .children(layers)
                        .child(list)
                        .children(link_line),
                )
                // The row the keys go to is brought into view.
                .child(fndn::focus::keep_in_view(&scroll)),
            on_intent.clone(),
            sidebar_folders::landed(
                &rows_in_order,
                outline.as_ref().unwrap_or(&Outline::default()),
                pinned_tabs,
            ),
        );
        // The pill stands over the list, which scrolls what it holds: the
        // two share a frame that takes the list's place among the blocks.
        let list = div()
            .relative()
            .flex()
            .flex_col()
            .map(|frame| match spaced {
                true => frame.flex_initial(),
                false => frame.flex_1(),
            })
            .min_h_0()
            .child(list)
            .children(pill);

        let mut favorites = favorites_grid::grid(
            favorites,
            fold.width() - 2. * PADDING,
            folded,
            on_intent.clone(),
            window,
            cx,
        );

        let mut live_folders = sidebar_live::list(
            live_folders,
            fold,
            hovers,
            pinned_rows > 0,
            on_intent.clone(),
            window,
            cx,
        );

        // Each part where the layout places it, once.
        let mut tools = Some(tools.into_any_element());
        let mut field = field.map(IntoElement::into_any_element);
        let mut list = Some(list.into_any_element());
        let mut spaces = spaces.filter(|spaces| spaces.switcher);
        // What plays out of view stands over the spaces, or at the foot
        // when the layout has none.
        let mut media = media_row::foot(media, fold.copy, on_intent.clone(), window, cx);
        let foot_at = blocks
            .iter()
            .position(|block| matches!(block, Block::Spaces))
            .unwrap_or(blocks.len());
        let last = blocks.len().saturating_sub(1);
        let mut placed: Vec<AnyElement> = Vec::with_capacity(blocks.len() + 1);
        for (at, block) in blocks.into_iter().enumerate() {
            if at == foot_at {
                placed.extend(media.take());
            }
            let part = match block {
                Block::Toolbar => tools.take(),
                Block::Address => field.take(),
                // The favorites come first: they are of every space.
                Block::Tabs => {
                    placed.extend(favorites.take());
                    placed.extend(live_folders.take());
                    list.take()
                }
                Block::NewTab => new_tab_row.take().map(|row| {
                    GlideList::new("new-tab-alone", px(ROW_HEIGHT))
                        .radius(px(ROW_RADIUS))
                        .row("new-tab-slot", row)
                        .into_any_element()
                }),
                // At the foot, the buttons are as far from the bottom as
                // from the side: they stand in from it to sit in the
                // middle of the rail.
                Block::Spaces => spaces.take().map(|spaces| {
                    div()
                        .flex_none()
                        .when(at == last, |row| row.mb(px(TOOL_INSET)))
                        .child(
                            SpaceBar::new(spaces, new_space.clone(), on_intent.clone())
                                .folding(fold.openness, fold.copy, TOOL_INSET)
                                .room(inside)
                                .aimed(aimed)
                                .reaching(reach.clone()),
                        )
                        .into_any_element()
                }),
                // Beside the rows, the other button asks for the
                // sidebar's menu.
                Block::Spacer => Some({
                    let on_intent = on_intent.clone();
                    let spacer = div()
                        .id(ElementId::named_usize("sidebar-spacer", at))
                        .flex_1();
                    context_menu::asking(spacer, under_menu, move |at, window, cx| {
                        on_intent(Intent::OpenSidebarMenu(at), window, cx)
                    })
                    .into_any_element()
                }),
                // The views keep their width while the sidebar folds, and
                // fade as its texts do: a rail has no room for them.
                Block::Views(views) => (fold.copy > 0.).then(|| {
                    div()
                        .flex_none()
                        .w(px(inside))
                        .opacity(fold.copy)
                        .child(views)
                        .into_any_element()
                }),
            };
            placed.extend(part);
        }
        placed.extend(media);

        div()
            .id("sidebar")
            .flex()
            .flex_col()
            .flex_none()
            .relative()
            .w(px(fold.width()))
            .h_full()
            .p(px(PADDING))
            .when(under_top_bar, |sidebar| sidebar.pt(px(0.)))
            .when(floating, |sidebar| {
                sidebar
                    .py(px(PADDING + TOOL_INSET))
                    // Its fill is clipped to a rectangle only: rounded, it
                    // leaves the page in view past the card's corners.
                    .rounded(px(tokens::RADIUS_CARD))
            })
            .when_some(keys, |sidebar, keys| sidebar.track_focus(&keys))
            .gap(px(tokens::SPACE_2))
            .overflow_hidden()
            // While it folds it lies over what is beside it: nothing under it
            // is under the pointer.
            .occlude()
            .bg(crate::material::canvas(cx))
            // The room of the system's buttons moves the window, as the
            // title bar they would be in does.
            .children(lights.then(|| {
                window_controls::handle()
                    .flex_none()
                    .h(px(window_controls::LIGHTS_STRIP
                        - PADDING
                        - tokens::SPACE_2))
            }))
            .children(placed)
            .child(edge(
                side,
                resizing,
                page_span,
                on_intent.clone(),
                window,
                cx,
            ))
            // Over all of it, what takes a swipe's scrolls before the list
            // scrolls with them.
            .children(catcher)
    }
}

/// The sidebar's inner edge, which resizes it: a band as wide as its
/// padding, with fndn's splitter handle along it. The pages follow the edge as it moves: they are put in
/// the room the shell gives them each frame. A double click gives the
/// sidebar its own width again.
/// How long the pointer rests on the sidebar's edge before the edge says
/// what a double click does: about as long as a tooltip waits.
const EDGE_HINT_REST: std::time::Duration = std::time::Duration::from_millis(700);

fn edge(
    side: Side,
    resizing: bool,
    page_span: (f32, f32),
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let (hovered, on_hover) =
        motion::hover_after("sidebar-edge", fndn::SplitterHandle::REST, window, cx);
    // The double click is said where it is done, as nothing else shows it,
    // once the pointer has rested a while longer. Not with GPUI's tooltip,
    // which stays when the pointer goes onto a page, a window of its own:
    // this follows the pointer as the handle does, and goes with it.
    let (hinted, on_hint) = motion::hover_after("sidebar-edge-hint", EDGE_HINT_REST, window, cx);
    let hint =
        (hinted > 0. && !resizing).then(|| {
            let at = window.mouse_position();
            layer(anchored().position(at).snap_to_window().child(
                div().opacity(hinted).child(Tooltip::build(
                    "Double-click to reset width",
                    None,
                    cx,
                )),
            ))
            .with_priority(1)
        });
    let grip = fndn::SplitterHandle::upright(hovered, resizing).span(page_span.0, page_span.1);
    div()
        .id("sidebar-edge")
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(EDGE))
        .map(|band| match side {
            Side::Left => band.right_0(),
            Side::Right => band.left_0(),
        })
        .cursor_col_resize()
        .on_hover(move |hovering, window, cx| {
            on_hover(hovering, window, cx);
            on_hint(hovering, window, cx);
        })
        .child(grip)
        .children(hint)
        .on_drag(SidebarEdge, |_, _, _, cx| cx.new(|_| EmptyView))
        .on_click(move |event, window, cx| {
            if event.click_count() == 2 {
                on_intent(Intent::ResetSidebarWidth, window, cx);
            }
        })
}

/// What the hairline between the pinned tabs and the others takes of the
/// list: fndn's separator, with the same space on each side.
fn rule_room() -> f32 {
    f32::from(GlideList::rule_room(px(ROW_GAP)))
}

/// What of the list of tabs is in view.
#[derive(Clone, Copy)]
struct View {
    /// How far down the list is scrolled.
    scrolled: f32,
    /// How tall the room the list shows is; 0 before it was first drawn.
    room: f32,
}

impl View {
    /// Whether the row that starts `top` down the list is near enough to
    /// what is in view to be drawn: in it, or within a room's height of it.
    /// Every row is, before the room is known.
    fn is_near(self, top: f32) -> bool {
        self.room <= 0.
            || (top + PITCH >= self.scrolled - self.room && top <= self.scrolled + 2. * self.room)
    }
}

/// The edge of the list past which the row that starts `top` down it and is
/// `height` high has gone, when less than half of it shows: the list is
/// scrolled `scrolled` down, in a room `room` high. None while half of it or
/// more is in view, and for a row that has no room yet.
fn out_of_view(top: f32, height: f32, scrolled: f32, room: f32) -> Option<Edge> {
    let shows = (top + height).min(scrolled + room) - top.max(scrolled);
    if height <= 0. || 2. * shows >= height {
        None
    } else if top < scrolled {
        Some(Edge::Top)
    } else {
        Some(Edge::Bottom)
    }
}

/// How far from the edge of the list the pill that brings the active tab
/// back stands, and its arrow's size.
const PILL_INSET: f32 = 6.;
const PILL_ARROW: f32 = 14.;
/// How far out towards its edge the pill is, and how small, as it starts to
/// come and once it has gone.
const PILL_TRAVEL: f32 = 8.;
const PILL_SCALE: f32 = 0.9;

/// How far the pill is shown, from 0 to 1: how far it has come out of its
/// edge, and how far it has faded in.
#[derive(Clone, Copy)]
struct PillShown {
    along: f32,
    fade: f32,
}

/// The pill that brings the list back to the active tab, at `edge`, shown by
/// `shown`: the tab's `icon` with an arrow towards the tab. It is a row's
/// height, round at its ends. On the rail there is room for its arrow alone:
/// the icon narrows away with the texts, and the pill closes to a circle.
fn back_pill(
    icon: Option<AnyElement>,
    edge: Edge,
    shown: PillShown,
    fold: Fold,
    kept: Entity<Kept>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let shadows = cx.theme().shadows();
    let (hovered, on_hover) = motion::hover("active-tab-pill-hover", window, cx);
    // It comes out of the edge the tab went past, growing from that edge as
    // a popover grows from what opened it, and goes back into it. GPUI
    // cannot scale what it draws: the pill's own box grows, from 90% of its
    // height and its ends, around the icons. Under reduced motion it only
    // fades.
    let still = cx.theme().reduced_motion();
    let (travel, scale) = match still {
        true => (0., 1.),
        false => (
            PILL_TRAVEL * (1. - shown.along),
            PILL_SCALE + (1. - PILL_SCALE) * shown.along,
        ),
    };
    let height = ROW_HEIGHT * scale;
    let radius = px(height / 2.);
    let inset = px(PILL_INSET - travel);
    let arrow = match edge {
        Edge::Top => IconName::ArrowUp,
        Edge::Bottom => IconName::ArrowDown,
    };
    let pill = div()
        .id("active-tab-pill")
        .relative()
        .flex()
        .items_center()
        .h(px(height))
        // Round with the arrow alone, and as far from the icon at its start
        // as from the arrow at its end once open.
        .px(px((height - PILL_ARROW) / 2. + 3. * fold.copy * scale))
        .rounded(radius)
        .bg(colors.surface)
        .opacity(shown.fade)
        .cursor_pointer()
        // The rows under it take no click and no hover from it, while the
        // wheel still scrolls the list.
        .block_mouse_except_scroll()
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .bg(faded(colors.hover, hovered)),
        )
        .children(icon.map(|icon| {
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .w(px(GLYPH * fold.copy))
                .h(px(GLYPH))
                .mr(px(ITEM_GAP * fold.copy))
                .overflow_hidden()
                .opacity(fold.copy)
                .child(div().flex_none().size(px(GLYPH)).child(icon))
        }))
        .child(
            div()
                .relative()
                .child(Icon::new(arrow).size(px(PILL_ARROW)).color(colors.ink_2)),
        )
        .elevated(radius, elevation(shadows.raised))
        .on_hover(on_hover)
        .tooltip(|_, cx| Tooltip::build("Back to the current tab", None, cx))
        .on_click(move |_, _, cx| {
            kept.update(cx, |kept, cx| {
                kept.returning = true;
                cx.notify();
            });
        });
    div()
        .absolute()
        .left_0()
        .right_0()
        .map(|strip| match edge {
            Edge::Top => strip.top(inset),
            Edge::Bottom => strip.bottom(inset),
        })
        .flex()
        .justify_center()
        .child(pill)
        .into_any_element()
}

/// Where the rows of the tabs are in the list.
#[derive(Debug, PartialEq)]
struct Rows {
    /// How far from the start of the list each row starts.
    tops: Vec<f32>,
    /// The row the hairline stands before, and the share of its room it
    /// takes. None while there are not both pinned tabs and others.
    rule: Option<(usize, f32)>,
}

/// Lays out the rows of the tabs, from the start of the list: the row that
/// opens one comes after them. `tabs` says
/// of each, in the order they are drawn, whether it is pinned and the share
/// of its room it takes, one that arrives or leaves taking less than all.
///
/// The hairline stands after the last pinned tab. It takes the share of its
/// room that the lesser of the two kinds takes of a row: it comes with the
/// first tab of a kind and goes with the last.
fn rows(tabs: &[(bool, f32)]) -> Rows {
    let room_of = |kind: bool| -> f32 {
        let of_kind = tabs.iter().filter(|(pinned, _)| *pinned == kind);
        of_kind.map(|(_, presence)| presence).sum()
    };
    let share = room_of(true).min(room_of(false)).min(1.);
    let rule = tabs
        .iter()
        .rposition(|(pinned, _)| *pinned)
        .map(|last| last + 1)
        .filter(|row| *row < tabs.len() && share > 0.)
        .map(|row| (row, share));
    let mut top = 0.;
    let tops = tabs
        .iter()
        .enumerate()
        .map(|(row, (_, presence))| {
            if rule.is_some_and(|(ruled, _)| ruled == row) {
                top += rule_room() * share;
            }
            let own = top;
            top += PITCH * presence;
            own
        })
        .collect();
    Rows { tops, rule }
}

/// Where each of `tabs` settles in the list, from its start: after the rows
/// above it, those arriving left out and those leaving kept until they are
/// gone, and past the hairline when it stands before row `rule` or above.
/// It changes when a row is moved, and not while rows take or give back
/// their room, which moves the rows after them as it is.
fn settled_places<T>(tabs: &[Present<T>], rule: Option<usize>) -> Vec<f32> {
    let mut top = 0.;
    tabs.iter()
        .enumerate()
        .map(|(row, tab)| {
            let own = top
                + if rule.is_some_and(|rule| row >= rule) {
                    rule_room()
                } else {
                    0.
                };
            if tab.presence >= 1. || tab.leaving {
                top += PITCH;
            }
            own
        })
        .collect()
}

/// Where the tabs are for a drag, each in its place: the `pinned` ones from
/// the start of the list, then the `others`, past the hairline when there
/// are both. The row that opens a tab, after them, is no place to land:
/// carried past the last tab, a tab lands last.
fn groups(pinned: usize, others: usize) -> Vec<Group> {
    let rule = if pinned > 0 && others > 0 {
        rule_room()
    } else {
        0.
    };
    vec![
        Group {
            count: pinned,
            first: 0.,
            pitch: PITCH,
        },
        Group {
            count: others,
            first: PITCH * pinned as f32 + rule,
            pitch: PITCH,
        },
    ]
}

/// The pin of a pinned tab's row, in the room a close button takes: the
/// titles of all the rows end on one line.
fn pin(opacity: f32, cx: &App) -> impl IntoElement {
    row_end::boxed().opacity(opacity).child(
        Icon::new(IconName::PushPin)
            .size(px(row_end::GLYPH))
            .color(cx.theme().colors().ink_3),
    )
}

/// A row of the sidebar: a glyph that stays where it is, and a text that
/// fades and drifts away as the sidebar folds. A row with no text leaves its
/// room to what is put after the glyph.
pub(crate) fn row(
    id: impl Into<ElementId>,
    glyph: impl IntoElement,
    text: SharedString,
    fold: Fold,
) -> Stateful<gpui::Div> {
    row_on(id, None, glyph, text, fold)
}

/// `row`, a level or more into folders: what it shows is `indent` further
/// in, and its fill is as wide as that of any row, as the highlight is.
pub(crate) fn indented<T: Styled>(row: T, indent: f32) -> T {
    row.pl(px(ROW_INSET + indent))
}

/// The group a row is, for its fill to follow a press on it.
const ROW_GROUP: &str = "sidebar-row";

/// What fills a row, its first child in [`row_on`]: `rest`, or `pressed`
/// while the row is. It is a layer of its own, for the rail to have it
/// smaller than the row at the ends of a card (see [`Fold::fill_insets`]). In a split it meets the
/// fills of the rows next to it.
pub(crate) fn row_fill(
    rest: gpui::Rgba,
    pressed: Option<gpui::Rgba>,
    end: Option<SplitEnd>,
    fold: Fold,
) -> AnyElement {
    in_row(div().id("row-fill"), end, fold)
        .bg(rest)
        .when_some(pressed, |fill, pressed| {
            fill.group_active(ROW_GROUP, move |fill| fill.bg(pressed))
        })
        .into_any_element()
}

/// Puts `layer` where the fill of a row is, with its corners.
fn in_row<T: Styled>(layer: T, end: Option<SplitEnd>, fold: Fold) -> T {
    let [top, bottom] = fold.fill_insets();
    let inset = |outer: bool, inset: f32| px(if outer { inset } else { 0. });
    let corner = |outer: bool| px(if outer { ROW_RADIUS } else { 0. });
    let first = matches!(end, None | Some(SplitEnd::First));
    let last = matches!(end, None | Some(SplitEnd::Last));
    layer
        .absolute()
        .left_0()
        .right_0()
        .top(inset(first, top))
        .bottom(inset(last, bottom))
        .rounded_t(corner(first))
        .rounded_b(corner(last))
}

/// The ring of a row that has the keys, around its fill.
pub(crate) fn row_ring(fold: Fold, cx: &App) -> impl IntoElement + use<> {
    in_row(div(), None, fold).child(crate::sidebar_keys::ring(ROW_RADIUS, cx))
}

/// A [`row`] with `fill` behind what it shows: see [`row_fill`].
pub(crate) fn row_on(
    id: impl Into<ElementId>,
    fill: Option<AnyElement>,
    glyph: impl IntoElement,
    text: SharedString,
    fold: Fold,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .group(ROW_GROUP)
        .relative()
        .children(fill)
        .flex()
        .items_center()
        .h(px(ROW_HEIGHT))
        .px(px(ROW_INSET))
        .gap(px(ITEM_GAP))
        .rounded(px(ROW_RADIUS))
        .overflow_hidden()
        .cursor_pointer()
        .child(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(GLYPH_BOX))
                .child(glyph),
        )
        .when(fold.copy > 0. && !text.is_empty(), |row| {
            row.child(
                div()
                    .relative()
                    .left(px(-fold.drift()))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .opacity(fold.copy)
                    .child(text),
            )
        })
}

/// The row of a tab of a split, at `end` of it: the rows of a split are
/// drawn as one, a hairline around them all and no corner between them.
/// Each but the last reaches over the gap under it, to the next.
fn in_split(
    row: Stateful<gpui::Div>,
    end: Option<SplitEnd>,
    fold: Fold,
    cx: &App,
) -> Stateful<gpui::Div> {
    let Some(end) = end else {
        return row;
    };
    let outline = in_row(div(), Some(end), fold)
        .border_color(cx.theme().colors().line)
        .border_l_1()
        .border_r_1();
    let (row, outline) = match end {
        SplitEnd::First => (row.rounded_b(px(0.)), outline.border_t_1()),
        SplitEnd::Middle => (row.rounded(px(0.)), outline),
        SplitEnd::Last => (row.rounded_t(px(0.)), outline.border_b_1()),
    };
    let row = match end {
        SplitEnd::Last => row,
        SplitEnd::First | SplitEnd::Middle => row.h(px(ROW_HEIGHT + ROW_GAP)),
    };
    row.child(outline)
}

/// The tabs of each split among `faces`, in the order of the list, by each
/// of its tabs: a split's tabs follow each other, from its first to its last.
fn split_faces<'a>(
    faces: impl IntoIterator<Item = &'a TabFace>,
) -> HashMap<TabId, Rc<Vec<TabFace>>> {
    let mut splits = HashMap::new();
    let mut open: Vec<TabFace> = Vec::new();
    for face in faces {
        match face.split {
            Some(SplitEnd::First) => open = vec![face.clone()],
            Some(SplitEnd::Middle) if !open.is_empty() => open.push(face.clone()),
            Some(SplitEnd::Last) if !open.is_empty() => {
                open.push(face.clone());
                let split = Rc::new(std::mem::take(&mut open));
                for face in split.iter() {
                    splits.insert(face.id, split.clone());
                }
            }
            _ => open.clear(),
        }
    }
    splits
}

/// A tab as it is carried under the pointer: its row, lifted off the list.
/// With Alt held, which carries the whole of its split, the split's rows
/// together, in their outline.
fn carried(
    tab: &TabFace,
    mates: Option<&[TabFace]>,
    fold: Fold,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let whole = mates.filter(|mates| mates.len() > 1 && window.modifiers().alt);
    let rows: Vec<AnyElement> = match whole {
        Some(mates) => mates
            .iter()
            .map(|mate| {
                let row = row(
                    mate.key("tab-carried-whole"),
                    mate.icon(GLYPH, window, cx),
                    mate.title.clone(),
                    fold,
                );
                in_split(row, mate.split, Fold::OPEN, cx).into_any_element()
            })
            .collect(),
        None => vec![
            row(
                tab.key("tab-carried"),
                tab.icon(GLYPH, window, cx),
                tab.title.clone(),
                fold,
            )
            // Picked with others, it says how many it carries.
            .children(tab.carried_count())
            .into_any_element(),
        ],
    };
    lifted(rows, fold, window, cx)
}

/// `rows` as they are carried under the pointer: lifted off the sidebar, as
/// wide as the rows of the list.
pub(crate) fn lifted(
    rows: Vec<AnyElement>,
    fold: Fold,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let shadows = cx.theme().shadows();
    // While the rows show it in what letting it go makes, it fades: its row
    // there is where it is.
    let previewing = cx.try_global::<Previewing>().is_some_and(|shown| shown.0);
    let shown = motion::follow(
        "tab-carried-shown",
        if previewing { 0. } else { 1. },
        Timing::FAST,
        window,
        cx,
    );
    div()
        .opacity(shown)
        // As wide as the rows of the list.
        .w(px(fold.width() - 2. * PADDING))
        .rounded(px(ROW_RADIUS))
        .bg(colors.surface)
        .elevated(px(ROW_RADIUS), elevation(shadows.raised))
        // Nothing of the shell is around it to take these from.
        .font_family(cx.theme().font_family())
        .text_size(px(tokens::TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.ink)
        .children(rows)
        .into_any_element()
}

/// The place a carried tab would land at, kept empty for it: the fill of the
/// current item, with no tab on it.
fn landing_place(
    id: ElementId,
    end: Option<SplitEnd>,
    fold: Fold,
    cx: &App,
) -> Stateful<gpui::Div> {
    div().id(id).relative().h(px(ROW_HEIGHT)).child(row_fill(
        cx.theme().colors().hover_2,
        None,
        end,
        fold,
    ))
}

/// Whether the rows show, this frame, what letting the carried tab go
/// would make, the tab among them: the tab under the pointer then fades
/// away, its row being in the list.
#[derive(Default)]
struct Previewing(bool);

impl gpui::Global for Previewing {}

/// The rows of the splits among rows that are each told by where they
/// stand in their split, if in one, and whether it has room: each split's
/// tabs follow each other, from its first to its last.
fn split_rows(rows: impl IntoIterator<Item = (Option<SplitEnd>, bool)>) -> Vec<SplitRows> {
    let mut splits = Vec::new();
    let mut first = None;
    for (at, (end, room)) in rows.into_iter().enumerate() {
        match end {
            Some(SplitEnd::First) => first = Some(at),
            Some(SplitEnd::Middle) => {}
            Some(SplitEnd::Last) => {
                if let Some(first) = first.take() {
                    splits.push(SplitRows {
                        first,
                        count: at + 1 - first,
                        room,
                    });
                }
            }
            None => first = None,
        }
    }
    splits
}

/// What is around a tab's row in the list, as it is drawn.
struct Around {
    /// What a carried tab let go onto it would do.
    onto: Onto,
    /// The tabs of its split, itself among them, when it is in one.
    mates: Option<Rc<Vec<TabFace>>>,
    /// How far in it is, in the folders that hold it.
    indent: f32,
}

fn tab_row(
    tab: Present<TabFace>,
    around: Around,
    fold: Fold,
    drag: &TabDrag,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let Present {
        item: tab, leaving, ..
    } = tab;
    let Around {
        onto,
        mates,
        indent,
    } = around;
    let id = tab.id;

    // Each state of the row is a colour or an opacity that fades.
    let active = motion::follow(
        tab.key("tab-active"),
        if tab.active { 1. } else { 0. },
        Timing::FAST,
        window,
        cx,
    );
    // A tab shown beside the active one is in view too, if not the one the
    // keys are in.
    let beside = motion::follow(
        tab.key("tab-beside"),
        if tab.beside { 1. } else { 0. },
        Timing::FAST,
        window,
        cx,
    );
    // The row a carried tab would be let go onto is washed with the accent
    // and says what letting it go does.
    let onto_shown = sidebar_folders::onto_shown(tab.key("tab-onto"), onto, window, cx);
    // A tab picked with others is washed with the accent, and drawn faint
    // while another of them is carried, which takes it along.
    let picked = tab.picked(window, cx);
    let along = motion::follow(
        tab.key("tab-carried-along"),
        if tab.carried_along {
            crate::tab_face::CARRIED_ALONG
        } else {
            1.
        },
        Timing::FAST,
        window,
        cx,
    );
    let (hovered, on_hover) = motion::hover(tab.key("tab-hover"), window, cx);
    // In the rail, what is unread is a dot over the icon's corner.
    let leading = div()
        .relative()
        .size(px(crate::tab_face::SITE_ICON))
        .child(tab.icon(GLYPH, window, cx))
        .children(tab.unread_corner(1. - fold.copy, cx));
    // Named, the row is the field its name is changed in, as a folder's
    // row is.
    if let Some(field) = tab.renaming.clone().filter(|_| fold.copy > 0. && !leaving) {
        return naming_row(&tab, leading, field, indent, fold, on_intent, cx);
    }

    let pinned = tab.pinned;
    // A pinned tab that is awake, or away from its pinned address, is put
    // back by its close button: it keeps its place.
    let closes = !pinned || tab.resets;
    let close_key = tab.key("close-tab");
    let close_asks = on_intent.clone();
    let close = move || {
        let on_intent = close_asks.clone();
        // The row has the keys: Delete closes its tab.
        RowButton::new(close_key.clone(), IconName::X, move |window, cx| {
            on_intent(Intent::Close(id), window, cx);
        })
        .reach(1.)
        // A pinned tab's is no close button: it says what it does.
        .when(pinned, |button| button.tooltip("Back to pinned page"))
    };
    // While the page sounds, or the tab is muted, a button says so and
    // mutes it or lets it be heard.
    let sound = tab
        .sound_button(on_intent.clone())
        .filter(|_| fold.copy > 0. && !leaving);
    // With a sound button, the close button's place folds away while it is
    // hidden, so the speaker stands at the row's end, where the close
    // button would, and steps aside as the close button comes. Without one,
    // the place stays, so the title does not move under the pointer.
    let close_folds = sound.is_some();
    let title = tab.told();
    let unread = if tab.unread.is_some() { 1. } else { 0. };
    // While a tab is carried nothing tells a title.
    let under_menu = tab.under_menu;
    let hinted = !under_menu && !drag.is_on();
    // The row is dragged by all of it but its buttons: the close button,
    // which a pinned tab's row has only while there is something to put
    // back, and the sound's.
    let buttons = if fold.copy > 0. {
        let count = u8::from(closes) + u8::from(sound.is_some());
        if count > 0 {
            row_end::INSET + f32::from(count) * row_end::SIZE
        } else {
            0.
        }
    } else {
        0.
    };
    let grip = drag.grip(tab.key("tab-grip"), id, buttons, {
        let tab = tab.clone();
        move |window, cx| carried(&tab, mates.as_deref().map(Vec::as_slice), fold, window, cx)
    });

    let fill = sidebar_folders::onto_fill(
        TabFace::picked_fill(
            mix(
                faded(colors.hover, beside),
                crate::material::chosen(cx),
                active,
            ),
            picked,
            cx,
        ),
        onto_shown,
        cx,
    );
    // Pressed, the row darkens, as fndn's rows do.
    let fill = row_fill(fill, Some(colors.hover_2), tab.split, fold);
    let row = row_on(tab.key("tab"), Some(fill), leading, tab.title.clone(), fold);
    row_end::ending(indented(row, indent))
        .font_weight(FontWeight::MEDIUM)
        .text_color(mix(
            colors.ink_2,
            colors.ink,
            // Unread, its title stands out as a live folder's item does.
            active.max(beside).max(picked).max(unread),
        ))
        .when(along < 1., |row| row.opacity(along))
        .map(|row| in_split(row, tab.split, fold, cx))
        .when(tab.keyed, |row| row.child(row_ring(fold, cx)))
        // A key's command about one tab acts on the tab under the pointer.
        .child(crate::aimed_tab::mark(id))
        .on_hover(on_hover)
        .children(tab.tidied_mark(fold.copy, cx))
        .children(sidebar_folders::onto_says(onto, onto_shown, fold, cx))
        .children(sidebar_folders::onto_edge(onto_shown, cx))
        .children(sound.map(|sound| {
            // The last of the row while the close button is folded away.
            let last = if pinned { 0. } else { 1. - hovered.max(active) };
            div()
                .flex_none()
                .opacity(fold.copy)
                .child(sound.reach(last))
        }))
        // A pinned tab's row has a pin where a close button would be, or
        // what its page says is unread. One that has something to put back
        // has the button too, in the pin's place, on the active row and
        // under the pointer.
        .when(fold.copy > 0. && pinned, |row| {
            let button = hovered.max(active) * f32::from(u8::from(closes && !leaving));
            let resting = fold.copy * (1. - button);
            row.child(
                div()
                    .relative()
                    .flex_none()
                    .child(match tab.unread {
                        Some(unread) => div()
                            .opacity(resting)
                            .child(crate::tab_face::unread_end(unread, cx))
                            .into_any_element(),
                        None => pin(resting, cx).into_any_element(),
                    })
                    .when(button > 0., |place| {
                        place.child(
                            div()
                                .absolute()
                                .top(px(-row_end::INSET))
                                .right_0()
                                .opacity(button * fold.copy)
                                .child(close()),
                        )
                    }),
            )
        })
        // The close button shows on the active row and under the pointer.
        .when(fold.copy > 0. && !pinned && !leaving, |row| {
            let shown = hovered.max(active);
            row.child(
                div()
                    .flex_none()
                    .opacity(shown * fold.copy)
                    .when(close_folds, |place| {
                        place
                            .w(px((row_end::SIZE + row_end::INSET) * shown))
                            .mr(px(-row_end::INSET * shown))
                            // It stands against the speaker, the row's gap
                            // taken back: two buttons of one kind, side by side.
                            .ml(px(-ITEM_GAP))
                            .overflow_hidden()
                    })
                    .child(close()),
            )
        })
        .when(!leaving, |row| {
            // A second click names the tab, in its row. With `Ctrl` or
            // `Shift` held, a click picks it with others.
            let activate = {
                let on_intent = on_intent.clone();
                move |event: &ClickEvent, window: &mut Window, cx: &mut App| match event
                    .click_count()
                {
                    2 => on_intent(Intent::TabName(TabNameAsk::Rename(id, None)), window, cx),
                    _ => on_intent(Intent::PickTab(id, pick_of(event, cx)), window, cx),
                }
            };
            row.when(hinted, |row| {
                row.tooltip(move |_, cx| Tooltip::build(title.clone(), None, cx))
            })
            .on_click(activate)
            .on_mouse_down(MouseButton::Middle, {
                let on_intent = on_intent.clone();
                move |_, window, cx| on_intent(Intent::Close(id), window, cx)
            })
            // The other button asks for the tab's menu, where the pointer
            // is. With a menu open, it moves the menu here.
            .map(|row| {
                context_menu::asking(row, under_menu, move |at, window, cx| {
                    on_intent(Intent::OpenTabMenu(id, at), window, cx)
                })
            })
            .child(grip)
        })
        .into_any_element()
}

/// The row of a tab whose name is being changed: the surface and the
/// accent ring of a field with the keys, the field where the title was. The
/// row fills the list edge to edge, which clips: the ring is inside its edge.
/// Enter keeps the name, Escape leaves it as it was, and so does a press
/// anywhere else, as in a folder's row.
fn naming_row(
    tab: &TabFace,
    leading: impl IntoElement,
    field: Entity<TextField>,
    indent: f32,
    fold: Fold,
    on_intent: IntentHandler,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let away = on_intent.clone();
    let row = row(tab.key("tab"), leading, SharedString::default(), fold);
    indented(row, indent)
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.ink)
        .bg(colors.surface)
        .cursor_text()
        .on_key_down(move |event, window, cx| {
            if let Some(asked) = tab_name::keyed(event) {
                cx.stop_propagation();
                on_intent(Intent::TabName(asked), window, cx);
            }
        })
        .on_mouse_down_out(move |_, window, cx| {
            away(Intent::TabName(TabNameAsk::Named(true)), window, cx)
        })
        .child(div().flex_1().min_w_0().opacity(fold.copy).child(field))
        .child(fndn::focus::inset_field_ring(
            ROW_RADIUS,
            colors.accent,
            colors.accent_tint,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pinned tab and one that is not, each with all of its room.
    const PINNED: (bool, f32) = (true, 1.);
    const OTHER: (bool, f32) = (false, 1.);

    #[test]
    fn the_rows_drawn_are_those_in_view_and_a_room_around_it() {
        let view = View {
            scrolled: 1000.,
            room: 300.,
        };
        // In view, and a room's height above and below it.
        assert!(view.is_near(1000.));
        assert!(view.is_near(1299.));
        assert!(view.is_near(700. - PITCH + 1.));
        assert!(view.is_near(1600.));
        // Farther: its room only.
        assert!(!view.is_near(700. - PITCH - 1.));
        assert!(!view.is_near(1601.));
        assert!(!view.is_near(0.));
        // Before the list was first drawn, every row is.
        let unknown = View {
            scrolled: 0.,
            room: 0.,
        };
        assert!(unknown.is_near(100_000.));
    }

    #[test]
    fn the_sidebar_is_as_wide_as_the_user_made_it_within_its_bounds() {
        assert_eq!(chosen_width(None), WIDTH);
        assert_eq!(chosen_width(Some(300)), 300.);
        assert_eq!(chosen_width(Some(20)), LEAST_WIDTH);
        assert_eq!(chosen_width(Some(4000)), MOST_WIDTH);
    }

    #[test]
    fn its_edge_dragged_far_enough_folds_it() {
        assert_eq!(Dragged::to(260.), Dragged::Open(260.));
        assert_eq!(Dragged::to(900.), Dragged::Open(MOST_WIDTH));
        // Short of its least width it holds there, until the pointer is
        // nearer the rail.
        assert_eq!(Dragged::to(LEAST_WIDTH - 20.), Dragged::Open(LEAST_WIDTH));
        assert_eq!(Dragged::to(RAIL), Dragged::Folded);
        assert_eq!(Dragged::to(-40.), Dragged::Folded);
    }

    #[test]
    fn the_rows_follow_each_other_from_the_start_of_the_list() {
        let rows = rows(&[OTHER, OTHER, OTHER]);
        assert_eq!(rows.tops, [0., PITCH, 2. * PITCH]);
    }

    #[test]
    fn a_row_settles_after_the_rows_wholly_there_and_past_the_hairline() {
        let row = |presence: f32, leaving: bool| Present {
            item: (),
            presence,
            leaving,
        };
        // A row, one arriving, a row, one leaving, then a row past the
        // hairline: the one arriving takes no room yet, the one leaving
        // keeps its own until it is gone.
        let tabs = [
            row(1., false),
            row(0.5, false),
            row(1., false),
            row(0.3, true),
            row(1., false),
        ];
        assert_eq!(
            settled_places(&tabs, Some(4)),
            [0., PITCH, PITCH, 2. * PITCH, 3. * PITCH + rule_room()]
        );
    }

    #[test]
    fn a_hairline_stands_between_the_pinned_tabs_and_the_others() {
        let rows = rows(&[PINNED, PINNED, OTHER, OTHER]);
        assert_eq!(rows.rule, Some((2, 1.)));
        let rule = rule_room();
        assert_eq!(rows.tops, [0., PITCH, 2. * PITCH + rule, 3. * PITCH + rule]);
    }

    #[test]
    fn there_is_no_hairline_without_both_kinds_of_tabs() {
        assert_eq!(rows(&[OTHER, OTHER]).rule, None);
        assert_eq!(rows(&[PINNED, PINNED]).rule, None);
        assert_eq!(rows(&[]).rule, None);
        assert_eq!(rows(&[PINNED, PINNED]).tops, [0., PITCH]);
    }

    #[test]
    fn the_hairline_comes_with_the_first_tab_of_a_kind_and_goes_with_the_last() {
        // The only pinned tab closes: the hairline gives its room back as
        // the row does.
        let closing = rows(&[(true, 0.25), OTHER]);
        assert_eq!(closing.rule, Some((1, 0.25)));
        assert_eq!(closing.tops, [0., 0.25 * PITCH + 0.25 * rule_room()]);
        // The first of the others opens under two pinned tabs.
        assert_eq!(rows(&[PINNED, PINNED, (false, 0.5)]).rule, Some((2, 0.5)));
        // One pinned tab of two closes: the other holds the hairline.
        assert_eq!(rows(&[(true, 0.25), PINNED, OTHER]).rule, Some((2, 1.)));
    }

    #[test]
    fn the_hairline_stays_under_the_pinned_tabs_while_a_tab_closes_above_them() {
        // The last of the others to close may still be drawn before a tab
        // that was pinned since.
        let rows = rows(&[(false, 0.5), PINNED, OTHER]);
        assert_eq!(rows.rule, Some((2, 1.)));
        assert_eq!(rows.tops, [0., 0.5 * PITCH, 1.5 * PITCH + rule_room()]);
    }

    #[test]
    fn a_drag_has_the_others_past_the_pinned_tabs_and_the_hairline() {
        let with_both = groups(2, 3);
        assert_eq!(with_both[0].count, 2);
        assert_eq!(with_both[0].first, 0.);
        assert_eq!(with_both[1].count, 3);
        assert_eq!(with_both[1].first, 2. * PITCH + rule_room());
        // The slots of a drag are where the rows are drawn.
        let rows = rows(&[PINNED, PINNED, OTHER, OTHER, OTHER]);
        assert_eq!(rows.tops[0], with_both[0].first);
        assert_eq!(rows.tops[2], with_both[1].first);
        assert_eq!(rows.tops[3], with_both[1].first + with_both[1].pitch);
        // Without both kinds no hairline is in the way.
        assert_eq!(groups(0, 3)[1].first, 0.);
        assert_eq!(groups(2, 0)[1].first, 2. * PITCH);
    }

    #[test]
    fn the_rows_of_each_split_run_from_its_first_to_its_last() {
        use SplitEnd::{First, Last, Middle};
        let splits = split_rows([
            (None, false),
            (Some(First), true),
            (Some(Middle), true),
            (Some(Last), true),
            (Some(First), false),
            (Some(Last), false),
            (None, false),
        ]);
        assert_eq!(
            splits,
            [
                SplitRows {
                    first: 1,
                    count: 3,
                    room: true
                },
                SplitRows {
                    first: 4,
                    count: 2,
                    room: false
                }
            ]
        );
        // A split whose first row is not listed is no split to land in.
        assert_eq!(split_rows([(Some(Middle), true), (Some(Last), true)]), []);
    }

    #[test]
    fn the_pill_stands_at_the_edge_the_active_tab_went_past() {
        // A room 300 high, scrolled 1000 down: it shows 1000 to 1300.
        let away = |top: f32| out_of_view(top, ROW_HEIGHT, 1000., 300.);
        assert_eq!(away(900.), Some(Edge::Top));
        assert_eq!(away(1400.), Some(Edge::Bottom));
        assert_eq!(away(1100.), None);
    }

    #[test]
    fn the_pill_stands_once_less_than_half_of_the_tab_shows() {
        let away = |top: f32| out_of_view(top, ROW_HEIGHT, 1000., 300.);
        // Half of it shows, at either edge: it is still in view.
        assert_eq!(away(1000. - ROW_HEIGHT / 2.), None);
        assert_eq!(away(1300. - ROW_HEIGHT / 2.), None);
        // Less than half.
        assert_eq!(away(1000. - ROW_HEIGHT / 2. - 1.), Some(Edge::Top));
        assert_eq!(away(1300. - ROW_HEIGHT / 2. + 1.), Some(Edge::Bottom));
    }

    #[test]
    fn a_tab_with_no_room_yet_has_no_pill() {
        assert_eq!(out_of_view(2000., 0., 1000., 300.), None);
    }
}
