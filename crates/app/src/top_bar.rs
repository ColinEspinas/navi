//! What runs along the top of the window: the window's own buttons, and with
//! them what the layout puts there of the address and the tabs.
//!
//! It is one of four things, as [`Top`] names them: nothing but the window's
//! buttons; a bar with the address; a strip of tabs over a bar with the
//! address; or one row that holds both. Whatever is left empty in it moves
//! the window, as a title bar does.
//!
//! It follows the toolbar of fndn's browser: quiet square buttons two
//! pixels apart, and the address in a subtle field that takes the room.

use crate::{
    address_field::AddressField,
    downloads_button::DownloadsButton,
    extensions_panel::ExtensionsButton,
    mod_view::ModViews,
    navigation::{self, NavButtons},
    sidebar,
    tab_face::TOOL,
    tab_strip::TabStrip,
    update_button::UpdateButton,
    window_controls,
};
use browser_core::settings::Top;
use fndn::tokens;
use gpui::{
    AnyElement, App, Div, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, Styled as _, Window, div, prelude::FluentBuilder as _,
    px,
};

/// The height of the bar that has nothing of the browser's in it.
const BARE: f32 = 32.;
/// The bar with the address, beside or above a sidebar: its field is level
/// with the sidebar's first row, with the sidebar's room above and under it.
const ADDRESS: f32 = sidebar::ROW_HEIGHT + 2. * sidebar::PADDING;
/// The strip of tabs, and the bar with the address under it.
/// The same room is kept over the tabs, between them and the address, and
/// under the address: the tabs stand in the middle of their row, and the
/// address at the top of its own.
const TABS: f32 = 38.;
const UNDER_TABS: f32 = 34.;
/// The one row with everything.
const ONE_ROW: f32 = 40.;
/// The height of the address field in a bar of the dense kind.
const DENSE_FIELD: f32 = 28.;
/// How far from the window's edge a strip of tabs starts, which puts the
/// first tab's icon over the first button of the bar under it.
const TABS_INSET: f32 = 6.;
/// What separates the buttons from the address, and the address from tabs:
/// a step of fndn's spacing, as the buttons of one group are a hairline
/// apart.
const GAP: f32 = tokens::SPACE_2;
/// The least room left empty in a bar that could be full, to move the
/// window by.
const HANDLE: f32 = 48.;
/// The address field's width in the one row, at its widest and narrowest,
/// and the share of the window it takes between them.
const ROW_FIELD: (f32, f32) = (160., 280.);
const ROW_FIELD_SHARE: f32 = 0.22;

#[derive(IntoElement)]
pub struct TopBar {
    top: Top,
    /// How far from its left end what the bar holds starts.
    inset: f32,
    /// The room the system's own buttons take at the bar's left end.
    leading: f32,
    address: Option<(NavButtons, AddressField)>,
    /// The downloads, after the address.
    downloads: Option<DownloadsButton>,
    /// The button of a version that is ready, after the downloads.
    update: Option<UpdateButton>,
    /// The extensions, after the address and before the downloads.
    extensions: Option<ExtensionsButton>,
    /// The views of mods in the toolbar, last of the buttons.
    views: Option<Entity<ModViews>>,
    tabs: Option<TabStrip>,
    controls: AnyElement,
    /// What the keys go through its controls in, as `F6` brings them.
    keys: Option<FocusHandle>,
}

impl TopBar {
    /// How tall the bar of `top` is.
    pub fn height(top: Top) -> f32 {
        match top {
            Top::Bare => BARE,
            Top::Address => ADDRESS,
            Top::TabsOverAddress => TABS + UNDER_TABS,
            Top::OneRow => ONE_ROW,
        }
    }

    /// How tall the address field is in the bar of `top`.
    pub fn field_height(top: Top) -> f32 {
        match top {
            Top::Bare | Top::Address => sidebar::ROW_HEIGHT,
            Top::TabsOverAddress | Top::OneRow => DENSE_FIELD,
        }
    }

    /// The width a strip of tabs may take in the bar of `top`, across a
    /// window `window_width` wide, with `tools` buttons after the address
    /// (the extensions, the downloads, a version that is ready), after the `leading` room
    /// of the system's own buttons.
    pub fn room_for_tabs(top: Top, window_width: Pixels, tools: usize, leading: f32) -> Pixels {
        let width = f32::from(window_width);
        let taken = match top {
            Top::Bare | Top::Address => width,
            Top::TabsOverAddress => TABS_INSET.max(leading),
            Top::OneRow => {
                let tools = tools as f32 * (TOOL + GAP);
                tokens::SPACE_2.max(leading)
                    + navigation::WIDTH
                    + GAP
                    + row_field_width(width)
                    + GAP
                    + tools
            }
        };
        px((width - taken - HANDLE - window_controls::trailing_room()).max(0.))
    }

    /// The bar of `top`, which ends with the window's `controls`.
    pub fn new(top: Top, controls: impl IntoElement) -> Self {
        Self {
            top,
            inset: tokens::SPACE_2,
            leading: 0.,
            address: None,
            downloads: None,
            update: None,
            extensions: None,
            views: None,
            tabs: None,
            controls: controls.into_any_element(),
            keys: None,
        }
    }

    /// The bar holds the keys in `keys` when `F6` brings them: Tab goes
    /// through its tabs and buttons.
    pub fn keys(mut self, keys: FocusHandle) -> Self {
        self.keys = Some(keys);
        self
    }

    /// How far from its left end what the bar holds starts.
    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }

    /// Keeps `room` free at the bar's left end: the system's own buttons
    /// are drawn there.
    pub fn leading(mut self, room: f32) -> Self {
        self.leading = room;
        self
    }

    /// Gives the bar the address to hold, with the buttons beside it.
    pub fn address(mut self, navigation: NavButtons, field: AddressField) -> Self {
        self.address = Some((navigation, field));
        self
    }

    /// Gives the bar the extensions to hold, after the address.
    pub fn extensions(mut self, extensions: Option<ExtensionsButton>) -> Self {
        self.extensions = extensions.map(|extensions| extensions.end().gap(GAP));
        self
    }

    /// Gives the bar the downloads to hold, after the address.
    pub fn downloads(mut self, downloads: Option<DownloadsButton>) -> Self {
        self.downloads = downloads.map(DownloadsButton::end);
        self
    }

    /// Gives the bar the button of a version that is ready, after the
    /// downloads.
    pub fn update(mut self, update: Option<UpdateButton>) -> Self {
        self.update = update;
        self
    }

    /// Gives the bar the views of mods in the toolbar, after the other
    /// buttons: see [`crate::mod_view`].
    pub fn views(mut self, views: Option<Entity<ModViews>>) -> Self {
        self.views = views;
        self
    }

    /// Gives the bar the tabs to hold.
    pub fn tabs(mut self, tabs: TabStrip) -> Self {
        self.tabs = Some(tabs);
        self
    }
}

/// How wide the address field is in the one row of a window `width` wide.
fn row_field_width(width: f32) -> f32 {
    (width * ROW_FIELD_SHARE).clamp(ROW_FIELD.0, ROW_FIELD.1)
}

/// Empty room of a bar: it moves the window.
fn handle() -> Div {
    window_controls::handle().h_full()
}

impl RenderOnce for TopBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            top,
            inset,
            leading,
            address,
            downloads,
            update,
            extensions,
            views,
            tabs,
            controls,
            keys,
        } = self;
        let views = views.map(|views| div().flex_none().child(views));
        let (navigation, field) = address.unzip();
        let row = |height: f32| div().flex().flex_none().items_center().h(px(height));
        let bar = div()
            .flex()
            .flex_col()
            .flex_none()
            .bg(crate::material::canvas(cx))
            .when_some(keys, |bar, keys| bar.track_focus(&keys));

        match top {
            Top::Bare => bar.child(row(BARE).child(handle().flex_1()).child(controls)),
            Top::Address => bar.child(
                row(ADDRESS)
                    .pl(px(inset.max(leading)))
                    .gap(px(GAP))
                    .children(navigation)
                    .child(div().flex_1().min_w_0().children(field))
                    .children(extensions)
                    .children(downloads)
                    .children(update)
                    .children(views)
                    .child(handle().flex_none().w(px(HANDLE - GAP)))
                    .child(controls),
            ),
            Top::TabsOverAddress => bar
                .child(
                    row(TABS)
                        .pl(px(TABS_INSET.max(leading)))
                        .children(tabs)
                        .child(handle().flex_1())
                        .child(controls),
                )
                .child(
                    row(UNDER_TABS)
                        .items_start()
                        .px(px(tokens::SPACE_2))
                        .gap(px(GAP))
                        .children(navigation)
                        .child(div().flex_1().min_w_0().children(field))
                        .children(extensions)
                        .children(downloads)
                        .children(update)
                        .children(views),
                ),
            Top::OneRow => {
                let field_width = row_field_width(f32::from(window.viewport_size().width));
                bar.child(
                    row(ONE_ROW)
                        .pl(px(tokens::SPACE_2.max(leading)))
                        .children(navigation)
                        .child(
                            div()
                                .flex_none()
                                .w(px(field_width))
                                .mx(px(GAP))
                                .children(field),
                        )
                        .children(
                            extensions
                                .map(|extensions| div().flex_none().mr(px(GAP)).child(extensions)),
                        )
                        .children(
                            downloads
                                .map(|downloads| div().flex_none().mr(px(GAP)).child(downloads)),
                        )
                        .children(update.map(|update| div().flex_none().mr(px(GAP)).child(update)))
                        .children(tabs)
                        .child(handle().flex_1())
                        .children(views.map(|views| views.mr(px(GAP))))
                        .child(controls),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_s_own_buttons_take_their_room_from_the_tabs() {
        let room = |top, leading: f32| f32::from(TopBar::room_for_tabs(top, px(1200.), 0, leading));
        for top in [Top::TabsOverAddress, Top::OneRow] {
            // Less than what the bar keeps at its left end anyway changes
            // nothing: the buttons are in that room.
            assert_eq!(room(top, 4.), room(top, 0.));
            assert!(room(top, 80.) < room(top, 0.));
            assert!(room(top, 80.) > room(top, 0.) - 80.);
        }
    }

    #[test]
    fn a_strip_of_tabs_leaves_room_to_move_the_window_by() {
        let room = |top, width: f32| f32::from(TopBar::room_for_tabs(top, px(width), 0, 0.));
        assert_eq!(
            room(Top::TabsOverAddress, 1200.),
            1200. - TABS_INSET - HANDLE - window_controls::trailing_room()
        );
        // In the one row the buttons and the address come first.
        assert!(room(Top::OneRow, 1200.) < room(Top::TabsOverAddress, 1200.) - ROW_FIELD.0);
        // A window too narrow for any tab gives none, not less than none.
        assert_eq!(room(Top::OneRow, 300.), 0.);
        // The bars without tabs have no room for them.
        assert_eq!(room(Top::Address, 1200.), 0.);
        // The downloads take their room from the tabs of the one row only.
        let with_downloads =
            |top| f32::from(TopBar::room_for_tabs(top, px(1200.), 1, 0.)) - room(top, 1200.);
        assert_eq!(with_downloads(Top::OneRow), -(TOOL + GAP));
        assert_eq!(with_downloads(Top::TabsOverAddress), 0.);
    }

    #[test]
    fn the_address_of_the_one_row_keeps_to_its_widths() {
        assert_eq!(row_field_width(400.), ROW_FIELD.0);
        assert_eq!(row_field_width(1000.), 220.);
        assert_eq!(row_field_width(2400.), ROW_FIELD.1);
    }
}
