//! The views of mods a window runs beyond those of its sidebar and its new
//! tab page: the slot at the top of the sidebar, the toolbar, the views the
//! blocks of its layout name, the pages of mods its tabs are on, and the
//! view open over it as a popover or a dialog.
//!
//! Each runs in a [`ModViews`] of its own, started when the layout, a tab
//! or a view first asks for it and stopped once nothing does.

use super::{GUTTER, Shell};
use crate::{
    built_in_page,
    mod_view::{self, ModViews},
    sidebar,
    top_bar::TopBar,
};
use browser_core::{
    BuiltIn, TabId,
    built_in::mod_page,
    layouts::{Arranged, Frame, Placed, Side, Top},
    mods::ViewPlace,
    session::PageUpdate,
};
use fndn::{Dialog, EmptyState, EmptyStateSize, IconName, PageHeader, Popover, tokens};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _,
    Styled as _, Window, div, px,
};

/// A view of a mod, by mod and view.
pub(super) type Named = (String, String);

/// A view of a mod open over the window.
pub(super) struct Overlay {
    /// A popover or a dialog.
    pub place: ViewPlace,
    pub named: Named,
    pub views: Entity<ModViews>,
}

/// What a window runs of the views of mods its layout places.
pub(super) struct LayoutViews {
    /// The slot at the top of the sidebar.
    pub top: Entity<ModViews>,
    /// The slot among the buttons of the address.
    pub toolbar: Entity<ModViews>,
    /// The views the blocks of the layout name, in their order.
    pub blocks: Vec<(Named, Entity<ModViews>)>,
    /// The page of a mod each tab on one shows.
    pub pages: Vec<(TabId, Named, Entity<ModViews>)>,
    pub overlay: Option<Overlay>,
}

impl LayoutViews {
    /// Every view the window runs here, for what the window tells them.
    pub fn all(&self) -> impl Iterator<Item = &Entity<ModViews>> {
        [&self.top, &self.toolbar]
            .into_iter()
            .chain(self.blocks.iter().map(|(_, views)| views))
            .chain(self.pages.iter().map(|(_, _, views)| views))
            .chain(self.overlay.as_ref().map(|overlay| &overlay.views))
    }

    /// The views of the block naming `named`, while they show something.
    pub fn block(&self, named: &Named, cx: &gpui::App) -> Option<Entity<ModViews>> {
        self.blocks
            .iter()
            .find(|(had, _)| had == named)
            .map(|(_, views)| views.clone())
            .filter(|views| views.read(cx).shows_anything())
    }

    /// The page of a mod the tab `tab` shows.
    pub fn page(&self, tab: TabId) -> Option<Entity<ModViews>> {
        self.pages
            .iter()
            .find(|(had, _, _)| *had == tab)
            .map(|(_, _, views)| views.clone())
    }
}

impl Shell {
    /// Starts the views of mods of `place`, or the one `only` names, in
    /// this window: what they ask of it, it does.
    pub(super) fn start_views(
        &self,
        place: ViewPlace,
        only: Option<Named>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ModViews> {
        let seen = self.seen(cx);
        let (browser, private) = (self.browser.clone(), self.session.is_private());
        let views = cx.new(|cx| match only {
            Some(named) => ModViews::one(browser, named, place, private, seen, cx),
            None => ModViews::new(browser, place, private, seen, cx),
        });
        cx.subscribe_in(&views, window, Self::mod_views_event)
            .detach();
        views
    }

    /// The window's tabs and spaces, and the options of its layout, as its
    /// views read them.
    pub(super) fn seen(&self, cx: &gpui::App) -> mod_view::Seen {
        let layout = self.browser.read(cx).layout().clone();
        mod_view::seen(&self.session).laid_out(&layout.options)
    }

    /// Runs the views the layout and the tabs ask for now, and stops those
    /// nothing asks for any more.
    pub(super) fn follow_layout_views(
        &mut self,
        layout: &Arranged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted: Vec<Named> = layout
            .sidebar
            .iter()
            .filter_map(|placed| match placed {
                Placed::View { id, view } => Some((id.clone(), view.clone())),
                _ => None,
            })
            .collect();
        let had: Vec<&Named> = self
            .layout_views
            .blocks
            .iter()
            .map(|(named, _)| named)
            .collect();
        if had != wanted.iter().collect::<Vec<_>>() {
            let mut before = std::mem::take(&mut self.layout_views.blocks);
            let mut blocks = Vec::with_capacity(wanted.len());
            for named in wanted {
                let views = match before.iter().position(|(had, _)| *had == named) {
                    Some(at) => before.swap_remove(at).1,
                    None => self.start_views(ViewPlace::Sidebar, Some(named.clone()), window, cx),
                };
                blocks.push((named, views));
            }
            self.layout_views.blocks = blocks;
        }

        // The pages of mods: one for each tab on one.
        let tabs: Vec<(TabId, Named)> = self
            .session
            .all_tabs()
            .filter(|tab| tab.built_in() == Some(BuiltIn::ModPage))
            .filter_map(|tab| {
                let (id, view) = mod_page(tab.url())?;
                Some((tab.id(), (id.to_string(), view.to_string())))
            })
            .collect();
        self.layout_views
            .pages
            .retain(|(tab, named, _)| tabs.iter().any(|(had, on)| had == tab && on == named));
        for (tab, named) in tabs {
            if self.layout_views.page(tab).is_none() {
                // The tab is called as the mod says, or by the mod's name.
                if let Some(one) = self.browser.read(cx).mods().mods().view(&named.0, &named.1) {
                    let title = one.view.title.clone().unwrap_or(one.name);
                    self.session.update(tab, PageUpdate::Title(title));
                }
                let views = self.start_views(ViewPlace::Page, Some(named.clone()), window, cx);
                self.layout_views.pages.push((tab, named, views));
            }
        }
    }

    /// What the page of a mod the tab `tab` is on shows: its view, or what
    /// keeps it from showing.
    pub(super) fn mod_page(&self, tab: TabId, cx: &App) -> AnyElement {
        let views = self
            .layout_views
            .page(tab)
            .filter(|views| views.read(cx).shows_anything());
        let title = self
            .session
            .tab(tab)
            .map(|tab| tab.title().to_string())
            .unwrap_or_default();
        let body = match views {
            Some(views) => views.into_any_element(),
            None => EmptyState::new("Nothing to show")
                .hint("The mod of this page is off, gone, or shows nothing yet.")
                .icon(IconName::Package)
                .size(EmptyStateSize::Block)
                .into_any_element(),
        };
        built_in_page::column(
            "mod-page",
            vec![PageHeader::new(title).into_any_element(), body],
        )
        .into_any_element()
    }

    /// The view open over the window: a dialog in its middle, or a popover
    /// under the toolbar, where the buttons of the address are: at the top
    /// of the sidebar when it holds them, at the end of the bar at the top
    /// otherwise.
    pub(super) fn overlay(&self, frame: Frame, cx: &mut Context<Self>) -> Option<AnyElement> {
        let overlay = self.layout_views.overlay.as_ref()?;
        let shell = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = shell.update(cx, |shell, cx| shell.close_overlay(cx));
        };
        let title = self
            .browser
            .read(cx)
            .mods()
            .mods()
            .view(&overlay.named.0, &overlay.named.1)
            .map(|one| one.view.title.clone().unwrap_or(one.name))
            .unwrap_or_default();
        Some(match overlay.place {
            ViewPlace::Dialog => Dialog::new("mod-dialog", true)
                .title(title)
                .on_dismiss(close)
                .child(overlay.views.clone())
                .into_any_element(),
            _ => {
                let in_sidebar = frame.top == Top::Bare;
                // A sidebar on the left starts at the top of the window; one
                // on the right, under the bar there.
                let below = match (in_sidebar, frame.sidebar) {
                    (true, Some(Side::Left)) => sidebar::PADDING + sidebar::ROW_HEIGHT,
                    (true, _) => TopBar::height(frame.top) + sidebar::ROW_HEIGHT,
                    (false, _) => TopBar::height(frame.top),
                };
                let popover = Popover::new("mod-popover", true)
                    .title(title)
                    .on_dismiss(close)
                    .child(overlay.views.clone());
                let anchor = div().absolute().top(px(below + tokens::SPACE_1));
                let anchor = match (in_sidebar, frame.sidebar) {
                    (true, Some(Side::Left)) => anchor
                        .left(px(sidebar::PADDING))
                        .child(div().relative().child(popover)),
                    (true, _) => anchor
                        .right(px(sidebar::PADDING))
                        .child(div().relative().child(popover.end())),
                    (false, _) => anchor
                        .right(px(GUTTER + tokens::SPACE_2))
                        .child(div().relative().child(popover.end())),
                };
                anchor.into_any_element()
            }
        })
    }

    /// Opens the view `named` over the window, in the place its mod gives
    /// it: a popover or a dialog. Another open there closes.
    pub(super) fn open_overlay(
        &mut self,
        named: Named,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self
            .browser
            .read(cx)
            .mods()
            .mods()
            .view(&named.0, &named.1)
            .map(|view| view.view.place)
            .filter(|place| matches!(place, ViewPlace::Popover | ViewPlace::Dialog));
        let Some(place) = place else {
            return;
        };
        if self
            .layout_views
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.named == named)
        {
            return;
        }
        let views = self.start_views(place, Some(named.clone()), window, cx);
        self.layout_views.overlay = Some(Overlay {
            place,
            named,
            views,
        });
        cx.notify();
    }

    /// Closes the view open over the window, if any.
    pub(super) fn close_overlay(&mut self, cx: &mut Context<Self>) {
        if self.layout_views.overlay.take().is_some() {
            cx.notify();
        }
    }
}
