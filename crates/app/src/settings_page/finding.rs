//! Opening the settings at a setting the user named in the command bar:
//! the page is on its section, scrolled to the card it is in.
//!
//! The command bar finds the setting in `browser_core::settings_sections`,
//! which names its card by its title. The shell keeps a [`SettingsScroll`]
//! for its window and says which card to bring into view in which tab; the
//! page passes it on as it is drawn, and the
//! [`Group`](super::group::Group) of that title scrolls the page to itself
//! once it is laid out.

use super::Section;
use browser_core::{Tab, TabId};
use fndn::IconName;
use gpui::{
    AnyElement, App, Global, IntoElement as _, ScrollHandle, Styled as _, canvas, point, px,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// How far under the top of the page a card brought into view stands: as
/// far as the first card does, level with the first section of the list.
const ABOVE_CARD: f32 = super::FIRST_CARD;

/// The icon of a section, in the list of sections and in the command bar.
pub fn section_icon(section: Section) -> IconName {
    match section {
        Section::General => IconName::SlidersHorizontal,
        Section::Search => IconName::MagnifyingGlass,
        Section::Appearance => IconName::Palette,
        Section::Privacy => IconName::EyeSlash,
        Section::Agents => IconName::Sparkle,
        Section::Shortcuts => IconName::Command,
    }
}

/// Where the cards of the settings are scrolled in each tab on them, and
/// the card to bring into view the next time a tab's are drawn. The shell
/// keeps one for its window: the page is drawn anew each time, and found
/// as it was left. A section is opened at its top.
#[derive(Clone, Default)]
pub struct SettingsScroll {
    tabs: Rc<RefCell<HashMap<TabId, (Section, ScrollHandle)>>>,
    card: Rc<Cell<Option<(TabId, &'static str)>>>,
}

impl SettingsScroll {
    /// Has the settings in `tab` scrolled to the card of this title the
    /// next time they are drawn.
    pub fn to_card(&self, tab: TabId, card: &'static str) {
        self.card.set(Some((tab, card)));
    }

    /// Where the settings in `tab` are scrolled, on the section its address
    /// names: at the top of a section they were not on.
    pub fn of(&self, tab: &Tab) -> PageScroll {
        let section = Section::of_url(tab.url()).unwrap_or_default();
        let tab = tab.id();
        let mut tabs = self.tabs.borrow_mut();
        let (shown, handle) = tabs
            .entry(tab)
            .or_insert_with(|| (section, ScrollHandle::new()));
        if *shown != section {
            *shown = section;
            *handle = ScrollHandle::new();
        }
        let card = match self.card.get() {
            Some((aimed, card)) if aimed == tab => {
                self.card.set(None);
                Some(card)
            }
            _ => None,
        };
        PageScroll {
            handle: handle.clone(),
            card,
        }
    }

    /// Forgets the tabs that are not on the settings any more.
    pub fn keep_only(&self, on_settings: impl Fn(TabId) -> bool) {
        self.tabs.borrow_mut().retain(|tab, _| on_settings(*tab));
    }
}

/// Where the settings in one tab are scrolled, and the card to bring into
/// view in this drawing.
#[derive(Clone, Default)]
pub struct PageScroll {
    handle: ScrollHandle,
    card: Option<&'static str>,
}

impl PageScroll {
    pub(super) fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    /// Has the card to bring into view be brought there in the drawing
    /// about to be made, and in that one only.
    pub(super) fn aim(&self, cx: &mut App) {
        match self.card {
            Some(card) => cx.set_global(InView {
                card,
                handle: self.handle.clone(),
            }),
            None if cx.has_global::<InView>() => drop(cx.remove_global::<InView>()),
            None => {}
        }
    }
}

/// The card the page being drawn brings into view.
struct InView {
    card: &'static str,
    handle: ScrollHandle,
}

impl Global for InView {}

/// What a card titled `title` draws to scroll the page to itself, when it
/// is the one to bring into view: nothing for the others.
pub(super) fn brought_into_view(
    title: Option<&gpui::SharedString>,
    cx: &mut App,
) -> Option<AnyElement> {
    let aimed = cx
        .try_global::<InView>()
        .is_some_and(|in_view| title.is_some_and(|title| title.as_ref() == in_view.card));
    if !aimed {
        return None;
    }
    let InView { handle, .. } = cx.remove_global::<InView>();
    // Laid out, the card knows where it stands in the page, and the page
    // where it is scrolled to: the next frame scrolls it so far further.
    let mark = canvas(
        move |bounds, window, _| {
            let page = handle.bounds();
            let offset = handle.offset();
            let below = bounds.top() - page.top() - px(ABOVE_CARD);
            let handle = handle.clone();
            window.on_next_frame(move |window, _| {
                handle.set_offset(point(offset.x, offset.y - below));
                window.refresh();
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0();
    Some(mark.into_any_element())
}

#[cfg(test)]
mod tests {
    use browser_core::settings_sections::PLACES;

    /// The settings page as it is written: where its cards are titled.
    const SOURCES: [&str; 7] = [
        include_str!("../settings_page.rs"),
        include_str!("ai_tools.rs"),
        include_str!("claude_helpers.rs"),
        include_str!("saved.rs"),
        include_str!("translation.rs"),
        include_str!("search.rs"),
        include_str!("shortcuts.rs"),
    ];

    #[test]
    fn every_card_the_command_bar_leads_to_is_titled_so() {
        for card in PLACES.iter().filter_map(|place| place.card) {
            let titled = format!(".title(\"{card}\")");
            assert!(
                SOURCES.iter().any(|source| source.contains(&titled)),
                "no card is titled {card:?}"
            );
        }
    }
}
