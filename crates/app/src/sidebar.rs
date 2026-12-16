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

use crate::shell::{Intent, IntentHandler};
use browser_core::{
    BuiltIn, Command, Keymap, Session, Settings, Tab, TabId, address, settings::Layout,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, GlideList, Icon, IconName, Kbd,
    KbdVariant, Shape, Spinner, Tooltip,
    motion::{self, Present, Timing, faded, mix},
    tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Image, InteractiveElement as _,
    IntoElement, MouseButton, ObjectFit, ParentElement as _, RenderOnce, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, WindowControlArea, div,
    img, prelude::FluentBuilder as _, px,
};
use std::{collections::HashMap, sync::Arc};

/// The widths of the sidebar: open, and folded to a rail.
const WIDTH: f32 = 224.;
const RAIL: f32 = 52.;
const PADDING: f32 = 8.;
const ROW_HEIGHT: f32 = 32.;
const ROW_GAP: f32 = 1.;
/// A row's padding at its start, and the box its glyph sits in: together
/// they put the glyph in the middle of the rail.
const ROW_INSET: f32 = 8.;
const GLYPH_BOX: f32 = 20.;
const GLYPH: f32 = 18.;
const SITE_ICON: f32 = 16.;
/// A top-row button, and what puts the fold button in the middle of the rail.
const TOOL: f32 = 28.;
const TOOL_INSET: f32 = (RAIL - TOOL) / 2. - PADDING;

#[derive(IntoElement)]
pub struct Sidebar {
    /// The title bar runs above the sidebar, which then needs no room of
    /// its own at the top.
    under_title_bar: bool,
    folded: bool,
    /// The user last pressed a key: what changes is there at once.
    instant: bool,
    address: Address,
    navigation: Navigation,
    tabs: Vec<TabRow>,
    shortcuts: Shortcuts,
    on_intent: IntentHandler,
}

/// Where the user is, as the pill at the top says it.
struct Address {
    glyph: IconName,
    text: SharedString,
    /// What the pill says when pointed at.
    hint: &'static str,
}

impl Address {
    fn of(tab: Option<&Tab>, settings: &Settings) -> Self {
        // A site the blocker leaves alone says so, in place of its lock.
        let watched = tab
            .is_some_and(|tab| tab.has_page() && settings.blocking && settings.exempts(tab.url()));
        let (glyph, text) = match tab.map(|tab| (tab.built_in(), tab.url())) {
            // Nowhere yet: the pill says what it is for.
            None | Some((Some(BuiltIn::NewTab), _)) => {
                (IconName::MagnifyingGlass, "Search or enter an address")
            }
            Some((Some(page @ BuiltIn::Settings), _)) => (IconName::Gear, page.title()),
            Some((Some(page @ BuiltIn::History), _)) => {
                (IconName::ClockCounterClockwise, page.title())
            }
            Some((None, url)) if watched => (IconName::Eye, address::site_of(url)),
            Some((None, url)) if url.starts_with("https://") => {
                (IconName::Lock, address::site_of(url))
            }
            Some((None, url)) => (IconName::Globe, address::site_of(url)),
        };
        Self {
            glyph,
            text: text.to_string().into(),
            hint: if watched {
                "Edit address. Ads are not blocked on this site."
            } else {
                "Edit address"
            },
        }
    }
}

#[derive(Default)]
struct Navigation {
    has_page: bool,
    can_go_back: bool,
    can_go_forward: bool,
}

#[derive(Clone)]
struct TabRow {
    id: TabId,
    title: SharedString,
    icon: Option<Arc<Image>>,
    /// What stands for the tab when it has no icon of a site.
    glyph: IconName,
    active: bool,
    loading: bool,
    asleep: bool,
}

struct Shortcuts {
    toggle_sidebar: Option<SharedString>,
    back: Option<SharedString>,
    forward: Option<SharedString>,
    reload: Option<SharedString>,
    new_tab: Option<SharedString>,
    edit_address: Option<SharedString>,
}

/// How far the sidebar is between rail and open, as its parts follow it.
#[derive(Clone, Copy)]
struct Fold {
    /// The width: 0 is the rail, 1 is open.
    openness: f32,
    /// The texts, which fade on their own, shorter time.
    copy: f32,
}

impl Sidebar {
    /// The room the sidebar takes in the window, once it has got there.
    pub fn width(folded: bool) -> f32 {
        if folded { RAIL } else { WIDTH }
    }

    pub fn new(
        session: &Session,
        settings: &Settings,
        icons: &HashMap<String, Arc<Image>>,
        keymap: &Keymap,
        folded: bool,
        instant: bool,
        on_intent: IntentHandler,
    ) -> Self {
        let shortcut = |command| {
            keymap
                .chord_for(command)
                .map(|chord| SharedString::from(chord.to_string()))
        };
        let active = session.active();
        Self {
            under_title_bar: settings.layout == Layout::SidebarRight,
            folded,
            instant,
            address: Address::of(active, settings),
            navigation: active.map_or_else(Navigation::default, |tab| Navigation {
                has_page: tab.has_page(),
                can_go_back: tab.can_go_back(),
                can_go_forward: tab.can_go_forward(),
            }),
            tabs: session
                .tabs()
                .iter()
                .map(|tab| TabRow::new(tab, session.active_id(), icons))
                .collect(),
            shortcuts: Shortcuts {
                toggle_sidebar: shortcut(Command::ToggleSidebar),
                back: shortcut(Command::Back),
                forward: shortcut(Command::Forward),
                reload: shortcut(Command::Reload),
                new_tab: shortcut(Command::NewTab),
                edit_address: shortcut(Command::EditAddress),
            },
            on_intent,
        }
    }
}

impl TabRow {
    fn new(tab: &Tab, active: Option<TabId>, icons: &HashMap<String, Arc<Image>>) -> Self {
        Self {
            id: tab.id(),
            title: tab.title().to_string().into(),
            icon: icons.get(address::site_of(tab.url())).cloned(),
            glyph: match tab.built_in() {
                Some(BuiltIn::NewTab) => IconName::AppWindow,
                Some(BuiltIn::Settings) => IconName::Gear,
                Some(BuiltIn::History) => IconName::ClockCounterClockwise,
                None => IconName::Globe,
            },
            active: active == Some(tab.id()),
            loading: tab.is_loading(),
            asleep: !tab.is_awake(),
        }
    }
}

impl RenderOnce for Sidebar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            under_title_bar,
            folded,
            instant,
            address,
            navigation,
            tabs,
            shortcuts,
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

        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(ROW_HEIGHT))
            .pl(px(TOOL_INSET))
            .child(
                tool("toggle-sidebar", IconName::SidebarSimple)
                    .tooltip("Toggle sidebar", shortcuts.toggle_sidebar)
                    .on_click(run(Command::ToggleSidebar)),
            )
            // The space between the buttons moves the window, as a title bar does.
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .when(fold.copy > 0., |tools| {
                tools.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(2.))
                        .opacity(fold.copy)
                        .child(
                            tool("back", IconName::ArrowLeft)
                                .disabled(!navigation.can_go_back)
                                .tooltip("Back", shortcuts.back)
                                .on_click(run(Command::Back)),
                        )
                        .child(
                            tool("forward", IconName::ArrowRight)
                                .disabled(!navigation.can_go_forward)
                                .tooltip("Forward", shortcuts.forward)
                                .on_click(run(Command::Forward)),
                        )
                        .child(
                            tool("reload", IconName::ArrowClockwise)
                                .disabled(!navigation.has_page)
                                .tooltip("Reload", shortcuts.reload)
                                .on_click(run(Command::Reload)),
                        ),
                )
            });

        let (address_hovered, on_address_hover) = motion::hover("address-hover", window, cx);
        let address_row = row(
            "address",
            Icon::new(address.glyph).size(px(SITE_ICON)),
            address.text,
            fold,
        )
        .flex_none()
        .bg(mix(colors.hover, colors.hover_2, address_hovered))
        .text_color(colors.ink_2)
        .on_hover(on_address_hover)
        .tooltip(move |_, cx| {
            let label = SharedString::from(address.hint);
            Tooltip::build(label, shortcuts.edit_address.clone(), cx)
        })
        .on_click(run(Command::EditAddress));

        let new_tab_row = row(
            "new-tab",
            Icon::new(IconName::Plus).size(px(GLYPH)),
            "New tab".into(),
            fold,
        )
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.ink_2)
        .when_some(shortcuts.new_tab.filter(|_| fold.copy > 0.), |row, keys| {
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
        let mut list = GlideList::new("tab-list", px(ROW_HEIGHT))
            .gap(px(ROW_GAP))
            .radius(px(tokens::RADIUS_CONTROL))
            .row("new-tab-slot", new_tab_row);
        for tab in tabs {
            let slot = ElementId::NamedInteger("tab-slot".into(), tab.item.id.as_u64());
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
            .when(under_title_bar, |sidebar| sidebar.pt(px(0.)))
            .gap(px(tokens::SPACE_2))
            .overflow_hidden()
            // While it folds it lies over what is beside it: nothing under it
            // is under the pointer.
            .occlude()
            .bg(colors.canvas)
            .child(tools)
            .child(address_row)
            .child(
                div()
                    .id("tabs")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list),
            )
    }
}

/// A quiet icon button of the sidebar's top row.
fn tool(id: &'static str, icon: IconName) -> Button {
    Button::new(id)
        .icon(icon)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .shape(Shape::Rounded)
        .muted()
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
                    .left(px(-tokens::MOTION_ENTER_SHIFT * (1. - fold.openness)))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .opacity(fold.copy)
                    .child(text),
            )
        })
}

fn tab_row(
    tab: Present<TabRow>,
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
    let key = |name: &'static str| ElementId::NamedInteger(name.into(), id.as_u64());

    // Each state of the row is a colour or an opacity that fades.
    let active = motion::follow(
        key("tab-active"),
        if tab.active { 1. } else { 0. },
        Timing::FAST.unless(instant),
        window,
        cx,
    );
    let loading = motion::follow(
        key("tab-loading"),
        if tab.loading { 1. } else { 0. },
        Timing::FAST,
        window,
        cx,
    );
    let (hovered, on_hover) = motion::hover(key("tab-hover"), window, cx);

    // The site's icon and the spinner share one cell and cross-fade.
    let icon = match tab.icon {
        Some(icon) => img(icon)
            .size(px(SITE_ICON))
            .rounded(px(3.))
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => Icon::new(tab.glyph)
            .size(px(GLYPH))
            .color(colors.ink_3)
            .into_any_element(),
    };
    let centered = || div().flex().items_center().justify_center();
    let leading = div()
        .relative()
        .size_full()
        .child(centered().size_full().opacity(1. - loading).child(icon))
        .when(loading > 0., |cell| {
            cell.child(
                centered()
                    .absolute()
                    .inset_0()
                    .opacity(loading)
                    .child(Spinner::new(key("tab-spinner")).size(px(SITE_ICON))),
            )
        });

    let resting = if tab.asleep {
        colors.ink_3
    } else {
        colors.ink_2
    };
    let close = {
        let on_intent = on_intent.clone();
        Button::new(key("close-tab"))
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

    row(key("tab"), leading, tab.title, fold)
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
            row.tooltip(move |_, cx| Tooltip::build(title.clone(), None, cx))
                .on_click(activate)
                .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                    on_intent(Intent::Close(id), window, cx)
                })
        })
        .into_any_element()
}
