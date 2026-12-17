//! The sidebar: where the user is, and their tabs.
//!
//! It shows what it is given and reports what the user asks for as an
//! [`Intent`]; it changes nothing itself.
//!
//! It follows fndn's sidebar. Folded, it is a rail: only its width changes,
//! so every glyph stays where it was, while the texts fade and drift away and
//! the rows narrow to squares. The page beside it follows its edge. The rows
//! share one highlight that glides with the pointer; the active tab's row is
//! filled. A tab that opens makes its room, and one that closes gives it back.
//!
//! With more tabs than fit, the list scrolls. When the user goes to another
//! tab, or the room changes, it scrolls by the least that shows that tab
//! whole. In between, the user scrolls it where they like.

use crate::{
    address_field::AddressField,
    downloads_panel::DownloadsButton,
    navigation::{self, NavButtons, shortcut},
    shell::{Intent, IntentHandler},
    tab_face::{TOOL, TabFace, tool},
    tab_strip::scroll_showing,
};
use browser_core::{Command, Keymap, TabId};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, GlideList, Icon, IconName, Kbd,
    KbdVariant, Shape, Tooltip,
    motion::{self, Present, Timing, faded, mix},
    tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, RenderOnce, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, WindowControlArea, div, point,
    prelude::FluentBuilder as _, px,
};

/// The widths of the sidebar: open, and folded to a rail.
const WIDTH: f32 = 224.;
const RAIL: f32 = 52.;
const PADDING: f32 = 8.;
/// The height of a row, and of the address field over the rows.
pub const ROW_HEIGHT: f32 = 32.;
const ROW_GAP: f32 = 1.;
/// A row's padding at its start, and the box its glyph sits in: together
/// they put the glyph in the middle of the rail.
const ROW_INSET: f32 = 8.;
const GLYPH_BOX: f32 = 20.;
const GLYPH: f32 = 18.;
/// What puts the fold button in the middle of the rail.
const TOOL_INSET: f32 = (RAIL - TOOL) / 2. - PADDING;

#[derive(IntoElement)]
pub struct Sidebar {
    /// A bar runs above the sidebar, which then needs no room of its own at
    /// the top.
    under_top_bar: bool,
    folded: bool,
    /// The user last pressed a key: what changes is there at once.
    instant: bool,
    /// The address and the buttons beside it, when the layout has them here
    /// and not at the top of the window.
    address: Option<(NavButtons, AddressField)>,
    /// The downloads, beside the buttons of the address.
    downloads: Option<DownloadsButton>,
    tabs: Vec<TabFace>,
    toggle: Option<SharedString>,
    new_tab: Option<SharedString>,
    on_intent: IntentHandler,
}

/// What the list of tabs keeps from one frame to the next.
#[derive(Default)]
struct Kept {
    /// The active tab, and the room the list had, when it was last drawn.
    active: Option<TabId>,
    room: f32,
    /// How far the list is scrolled.
    scroll: ScrollHandle,
    /// The list is on its way to showing the active tab, or keeps it in
    /// sight while tabs open and close around it.
    revealing: bool,
}

/// How far the sidebar is between rail and open, as its parts follow it.
#[derive(Clone, Copy)]
struct Fold {
    /// The width: 0 is the rail, 1 is open.
    openness: f32,
    /// The texts, which fade on their own, shorter time.
    copy: f32,
}

impl Fold {
    /// How far a text has drifted towards its glyph.
    fn drift(self) -> f32 {
        tokens::MOTION_ENTER_SHIFT * (1. - self.openness)
    }
}

impl Sidebar {
    /// The room the sidebar takes in the window, once it has got there.
    pub fn width(folded: bool) -> f32 {
        if folded { RAIL } else { WIDTH }
    }

    /// An open sidebar that lists `tabs`.
    pub fn new(tabs: Vec<TabFace>, keymap: &Keymap, on_intent: IntentHandler) -> Self {
        Self {
            under_top_bar: false,
            folded: false,
            instant: false,
            address: None,
            downloads: None,
            tabs,
            toggle: shortcut(keymap, Command::ToggleSidebar),
            new_tab: shortcut(keymap, Command::NewTab),
            on_intent,
        }
    }

    pub fn folded(mut self, folded: bool) -> Self {
        self.folded = folded;
        self
    }

    /// What changes is there at once: the user last pressed a key.
    pub fn instant(mut self, instant: bool) -> Self {
        self.instant = instant;
        self
    }

    /// A bar runs above the sidebar: it keeps no room of its own at the top.
    pub fn under_top_bar(mut self, under: bool) -> Self {
        self.under_top_bar = under;
        self
    }

    /// Has the sidebar hold the address, over its tabs.
    pub fn address(mut self, navigation: NavButtons, field: AddressField) -> Self {
        self.address = Some((navigation, field));
        self
    }

    /// Has the sidebar hold the downloads, beside the buttons of the address.
    pub fn downloads(mut self, downloads: Option<DownloadsButton>) -> Self {
        self.downloads = downloads;
        self
    }
}

impl RenderOnce for Sidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            under_top_bar,
            folded,
            instant,
            address,
            downloads,
            tabs,
            toggle,
            new_tab,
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
            openness: motion::follow(
                "sidebar-openness",
                open,
                Timing::MOVE.unless(instant),
                window,
                cx,
            ),
            copy: motion::follow(
                "sidebar-copy",
                open,
                Timing::BASE.unless(instant),
                window,
                cx,
            ),
        };
        let (navigation, field) = address.unzip();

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
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .children(
                navigation
                    .filter(|_| fold.copy > 0.)
                    .map(|navigation| navigation.opacity(fold.copy)),
            )
            .children(downloads.filter(|_| fold.copy > 0.).map(|downloads| {
                div()
                    .flex_none()
                    .ml(px(navigation::GAP))
                    .child(downloads.opacity(fold.copy))
            }));
        let field = field.map(|field| {
            div()
                .flex_none()
                .child(field.folding(fold.copy, fold.drift()))
        });

        let new_tab_row = row(
            "new-tab",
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
                    .child(Kbd::new(keys).variant(KbdVariant::Plain)),
            )
        })
        .on_click(run(Command::NewTab));

        let tabs = motion::presence(
            "tabs-present",
            tabs.into_iter().map(|tab| (tab.id, tab)).collect(),
            Timing::REVEAL.unless(instant),
            window,
            cx,
        );
        // Where the active tab's row is in the list, under the row that
        // opens a tab: the rows have one height, so no frame is needed to
        // measure them.
        let pitch = ROW_HEIGHT + ROW_GAP;
        let settled = tabs.iter().all(|tab| tab.presence == 1.);
        let mut top = pitch;
        let mut place = None;
        for tab in &tabs {
            if tab.item.active && !tab.leaving {
                // The first tab brings the row over it along: the list is
                // then at its start, where it reads as whole.
                place = Some(if top == pitch {
                    (0., pitch + ROW_HEIGHT * tab.presence)
                } else {
                    (top, ROW_HEIGHT * tab.presence)
                });
            }
            top += pitch * tab.presence;
        }
        let active = tabs
            .iter()
            .find(|tab| tab.item.active && !tab.leaving)
            .map(|tab| tab.item.id);

        // The list scrolls to show the active tab when that tab or the room
        // changes, and not otherwise: the user may have scrolled away from
        // it. It glides there when the user chose the tab, and while tabs
        // open or close it stays on the tab frame by frame.
        let kept = window.use_keyed_state("sidebar-kept", cx, |_, _| Kept::default());
        let (chosen, revealing, scroll) = {
            let kept = kept.read(cx);
            let another = kept.active != active;
            let room = f32::from(kept.scroll.bounds().size.height);
            (
                another && kept.active.is_some(),
                kept.revealing || another || kept.room != room,
                kept.scroll.clone(),
            )
        };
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
        let glide = if chosen && settled {
            Timing::GLIDE.unless(instant)
        } else {
            Timing::NONE
        };
        let scrolled = motion::follow("sidebar-scroll", showing, glide, window, cx);
        scroll.set_offset(point(px(0.), px(-scrolled)));
        kept.update(cx, |kept, _| {
            kept.active = active;
            kept.room = room;
            kept.revealing = revealing && (room <= 0. || scrolled != showing || !settled);
        });

        let mut list = GlideList::new("tab-list", px(ROW_HEIGHT))
            .gap(px(ROW_GAP))
            .radius(px(tokens::RADIUS_CONTROL))
            .row("new-tab-slot", new_tab_row);
        for tab in tabs {
            let slot = tab.item.key("tab-slot");
            let presence = tab.presence;
            let row = tab_row(tab, fold, instant, on_intent.clone(), window, cx);
            list = list.row_present(slot, row, presence);
        }

        div()
            .id("sidebar")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(RAIL + (WIDTH - RAIL) * fold.openness))
            .h_full()
            .p(px(PADDING))
            .when(under_top_bar, |sidebar| sidebar.pt(px(0.)))
            .gap(px(tokens::SPACE_2))
            .overflow_hidden()
            // While it folds it lies over what is beside it: nothing under it
            // is under the pointer.
            .occlude()
            .bg(colors.canvas)
            .child(tools)
            .children(field)
            .child(
                div()
                    .id("tabs")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .child(list),
            )
    }
}

/// A row of the sidebar: a glyph that stays where it is, and a text that
/// fades and drifts away as the sidebar folds.
fn row(
    id: impl Into<ElementId>,
    glyph: impl IntoElement,
    text: SharedString,
    fold: Fold,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(ROW_HEIGHT))
        .px(px(ROW_INSET))
        .gap(px(6.))
        .rounded(px(tokens::RADIUS_CONTROL))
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
        .when(fold.copy > 0., |row| {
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

fn tab_row(
    tab: Present<TabFace>,
    fold: Fold,
    instant: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let Present {
        item: tab, leaving, ..
    } = tab;
    let id = tab.id;

    // Each state of the row is a colour or an opacity that fades.
    let active = motion::follow(
        tab.key("tab-active"),
        if tab.active { 1. } else { 0. },
        Timing::FAST.unless(instant),
        window,
        cx,
    );
    let (hovered, on_hover) = motion::hover(tab.key("tab-hover"), window, cx);
    let leading = tab.icon(GLYPH, window, cx);

    let resting = if tab.asleep {
        colors.ink_3
    } else {
        colors.ink_2
    };
    let close = {
        let on_intent = on_intent.clone();
        Button::new(tab.key("close-tab"))
            .icon(IconName::X)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .muted()
            .on_click(move |_, window, cx| {
                // The row under the button would take the click as its own.
                cx.stop_propagation();
                on_intent(Intent::Close(id), window, cx);
            })
    };
    let title = tab.title.clone();
    let hinted = tab.hinted;

    row(tab.key("tab"), leading, tab.title.clone(), fold)
        .font_weight(FontWeight::MEDIUM)
        .bg(faded(colors.hover_2, active))
        .text_color(mix(resting, colors.ink, active))
        .on_hover(on_hover)
        // The close button shows on the active row and under the pointer.
        .when(fold.copy > 0. && !leaving, |row| {
            row.child(
                div()
                    .flex_none()
                    .opacity(hovered.max(active) * fold.copy)
                    .child(close),
            )
        })
        .when(!leaving, |row| {
            let activate = {
                let on_intent = on_intent.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on_intent(Intent::Activate(id), window, cx)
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
            // The other button asks for the tab's menu, where the pointer is.
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                // The menu takes the keys: the press gives them to nothing
                // that lies under the tab.
                window.prevent_default();
                on_intent(Intent::OpenTabMenu(id, event.position), window, cx)
            })
        })
        .into_any_element()
}
