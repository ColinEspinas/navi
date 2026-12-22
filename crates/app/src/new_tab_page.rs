//! The new tab page: where a tab starts, and what shows when no tab is open.
//!
//! It offers what the user most likely wants next: the command bar, and the
//! sites they go to most. It shows what it is given and reports what the user
//! asks for as an [`Intent`].

use crate::site_icons::{self, SiteIcons};
use crate::{
    command_bar,
    link_drop::{self, ImageZone},
    mod_view::ModViews,
    shell::{Intent, IntentHandler},
};
use browser_core::{Command, History, Keymap, address, history::Timestamp};
use fndn::{
    ActiveTheme as _, Elevated as _, EmptyState, EmptyStateSize, Icon, IconName, Kbd, Tooltip,
    elevation,
    motion::{self, mix},
    tokens,
};
use gpui::{
    App, ElementId, Entity, Image, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative,
};
use std::sync::Arc;

/// As wide as the command bar, which opens over the field.
const WIDTH: f32 = 640.;
/// How far down the page the field is, as a share of the page's height: a
/// little above the middle, where the eye lands. The command bar opens at the
/// same place, so that here it takes the place of the field.
pub const FIELD_FROM_TOP: f32 = 0.2;
/// How many sites are offered: two rows of them.
const SITES: usize = 8;
const SITES_PER_ROW: f32 = 4.;
const SITE_GAP: f32 = 8.;
const SITE_ICON_BOX: f32 = 48.;
const SITE_ICON: f32 = 24.;

#[derive(IntoElement)]
pub struct NewTabPage {
    /// The tab is a private one: it says what that means, and shows nothing
    /// of where the user has been.
    private: bool,
    sites: Vec<Site>,
    edit_address: Option<SharedString>,
    on_intent: IntentHandler,
    /// The views mods add to the page, under its sites, when any shows
    /// something.
    views: Option<Entity<ModViews>>,
    /// An image is carried over the field.
    image_over: bool,
}

struct Site {
    name: SharedString,
    url: String,
    /// What the tile's tooltip says: the page it opens.
    page: SharedString,
    icon: Option<Arc<Image>>,
}

impl NewTabPage {
    pub fn new(
        history: &History,
        icons: &SiteIcons,
        keymap: &Keymap,
        now: Timestamp,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            private: false,
            sites: history
                .top_sites(now, SITES)
                .into_iter()
                .map(|visited| {
                    let site = address::site_of(&visited.url);
                    Site {
                        name: site.to_string().into(),
                        url: visited.url.clone(),
                        page: if visited.title.is_empty() {
                            address::display(&visited.url).to_string().into()
                        } else {
                            visited.title.clone().into()
                        },
                        icon: icons.get(site).cloned(),
                    }
                })
                .collect(),
            edit_address: keymap
                .chord_for(Command::EditAddress)
                .map(|chord| chord.to_string().into()),
            on_intent,
            views: None,
            image_over: false,
        }
    }

    /// Shows the views mods add to the page, when any shows something.
    pub fn views(mut self, views: Option<Entity<ModViews>>) -> Self {
        self.views = views;
        self
    }

    /// Says that an image is carried over the field, which would take it.
    pub fn image_over(mut self, over: bool) -> Self {
        self.image_over = over;
        self
    }
}

impl NewTabPage {
    /// The page a private tab starts on.
    pub fn private(keymap: &Keymap, on_intent: IntentHandler) -> Self {
        Self {
            private: true,
            sites: Vec::new(),
            edit_address: keymap
                .chord_for(Command::EditAddress)
                .map(|chord| chord.to_string().into()),
            on_intent,
            views: None,
            image_over: false,
        }
    }
}

impl RenderOnce for NewTabPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let on_intent = self.on_intent;

        // The field is the command bar at rest: pressing it opens the bar,
        // whose field row it has the measures and the corners of. It looks
        // as fndn's outline field that opens something: the field fill on a
        // hairline, the hover fill under the pointer, darker pressed.
        let (field_hovered, on_field_hover) = motion::hover("new-tab-field-hover", window, cx);
        let field = div()
            .id("new-tab-field")
            .map(|field| {
                fndn::focus::pressable(
                    field,
                    &"new-tab-field".into(),
                    command_bar::RADIUS,
                    window,
                    cx,
                )
            })
            .flex()
            .flex_none()
            .items_center()
            .h(px(command_bar::FIELD_HEIGHT))
            .px(px(command_bar::FIELD_INSET))
            .gap(px(command_bar::FIELD_GAP))
            .rounded(px(command_bar::RADIUS))
            .bg(mix(colors.field, colors.hover, field_hovered))
            .elevated(
                px(command_bar::RADIUS),
                elevation(cx.theme().shadows().hairline),
            )
            .active(|field| field.bg(colors.hover_2))
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink_3)
            .cursor_pointer()
            .on_hover(on_field_hover)
            .relative()
            .child(link_drop::image_zone(ImageZone::NewTab))
            .map(|field| match self.image_over {
                true => field
                    .child(command_bar::drop_prompt(command_bar::DROP_PROMPT, cx))
                    .child(command_bar::drop_ring(command_bar::RADIUS, cx)),
                false => field
                    .child(Icon::new(IconName::MagnifyingGlass).size(px(command_bar::FIELD_ICON)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child("Search or enter an address"),
                    ),
            })
            .when_some(self.edit_address, |field, keys| field.child(Kbd::new(keys)))
            .on_click({
                let on_intent = on_intent.clone();
                move |_, window, cx| on_intent(Intent::Run(Command::EditAddress), window, cx)
            });

        let sites = if self.private {
            div().flex().justify_center().child(
                EmptyState::new("This tab is private")
                    .size(EmptyStateSize::Block)
                    .icon(IconName::Detective)
                    .hint(
                        "No history is saved here, and site data goes when you close the last \
                         private tab. Downloads stay.",
                    ),
            )
        } else if self.sites.is_empty() {
            div().flex().justify_center().child(
                EmptyState::new("No sites yet")
                    .size(EmptyStateSize::Block)
                    .icon(IconName::Globe)
                    .hint("Your most visited sites appear here."),
            )
        } else {
            let tile_width = (WIDTH - SITE_GAP * (SITES_PER_ROW - 1.)) / SITES_PER_ROW;
            div().flex().flex_wrap().gap(px(SITE_GAP)).children(
                self.sites.into_iter().enumerate().map(|(index, site)| {
                    site.tile(index, tile_width, on_intent.clone(), window, cx)
                }),
            )
        };

        div()
            .id("new-tab-page")
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .px(px(tokens::SPACE_4))
            // The views of mods may run past the page's foot.
            .overflow_y_scroll()
            .child(div().flex_none().h(relative(FIELD_FROM_TOP)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(WIDTH))
                    .max_w_full()
                    .gap(px(tokens::SPACE_6))
                    .child(field)
                    .child(sites)
                    .children(self.views),
            )
            .child(div().flex_none().h(px(tokens::SPACE_6)))
    }
}

impl Site {
    fn tile(
        self,
        index: usize,
        width: f32,
        on_intent: IntentHandler,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let key = |name: &'static str| ElementId::NamedInteger(name.into(), index as u64);
        let (hovered, on_hover) = motion::hover(key("site-hover"), window, cx);
        let icon = site_icons::mark(self.icon, SITE_ICON, cx);
        let (url, page) = (self.url, self.page);
        div()
            .id(key("site"))
            .map(|tile| fndn::focus::pressable(tile, &key("site"), tokens::RADIUS_CARD, window, cx))
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .w(px(width))
            .py(px(tokens::SPACE_3))
            .px(px(tokens::SPACE_2))
            .gap(px(tokens::SPACE_2))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(mix(colors.surface, colors.hover, hovered))
            .cursor_pointer()
            .on_hover(on_hover)
            // Pressed: the background only, as every row.
            .active(|style| style.bg(colors.hover_2))
            .tooltip(move |_, cx| Tooltip::build(page.clone(), None, cx))
            .on_click(move |_, window, cx| on_intent(Intent::Go(url.clone()), window, cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(SITE_ICON_BOX))
                    .rounded_full()
                    .bg(colors.field)
                    .child(icon),
            )
            .child(
                // A long name wraps, on two lines at most, as fndn's tiles
                // do.
                div()
                    .w_full()
                    .line_clamp(2)
                    .text_center()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(mix(colors.ink_2, colors.ink, hovered))
                    .child(self.name),
            )
    }
}
