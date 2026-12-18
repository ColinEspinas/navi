//! The archive's page: the tabs that left, the last first, by the day they
//! left on, to bring one back where it was, to forget one or to forget
//! them all. See [`browser_core::archive`].
//!
//! The page holds what the user typed to narrow the list and a copy of the
//! archive as the shell last gave it. It changes nothing itself: each
//! button asks the shell.

use crate::{
    built_in_page,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    address,
    archive::{self, Archive, ArchiveAfter, Why},
    calendar::Clock,
};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Card, CardBody, EmptyState,
    EmptyStateSize, Icon, IconName, InputGroup, PageHeader, Shape, TextField, TextFieldEvent,
    tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight, Image,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img, px,
};
use std::{collections::HashMap, sync::Arc};

const SITE_ICON: f32 = 16.;

/// What the page asks of the shell about the archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveAsk {
    /// Bring this tab back where it was, and go to it.
    Restore(u64),
    /// Forget this tab.
    Forget(u64),
    /// Forget every tab.
    Clear,
}

pub struct ArchivePage {
    search: Entity<TextField>,
    archive: Archive,
    /// Which state of the archive and the icons this page copied.
    revision: Option<(u64, u64)>,
    icons: HashMap<String, Arc<Image>>,
    clock: Clock,
    after: ArchiveAfter,
    on_intent: Option<IntentHandler>,
    /// The user was asked whether to forget everything.
    confirming: bool,
}

impl ArchivePage {
    pub fn new(clock: Clock, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search archived tabs"));
        cx.subscribe(&search, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
        })
        .detach();
        Self {
            search,
            archive: Archive::new(),
            revision: None,
            icons: HashMap::new(),
            clock,
            after: ArchiveAfter::Never,
            on_intent: None,
            confirming: false,
        }
    }

    /// Shows the archive and the icons of its sites as they are at
    /// `revision`, numbers that change when one of them does: what is
    /// already shown is not copied again. `after` is how long a tab goes
    /// unseen before it comes here, as the settings say.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        archive: &Archive,
        icons: &HashMap<String, Arc<Image>>,
        revision: (u64, u64),
        after: ArchiveAfter,
        clock: Clock,
        on_intent: IntentHandler,
        cx: &mut Context<Self>,
    ) {
        self.on_intent = Some(on_intent);
        let same_minute = self.clock.now / 60 == clock.now / 60;
        if self.revision == Some(revision) && same_minute && self.after == after {
            return;
        }
        if self.revision != Some(revision) {
            self.archive = archive.clone();
            self.icons.clone_from(icons);
            self.revision = Some(revision);
        }
        self.after = after;
        self.clock = clock;
        cx.notify();
    }

    /// Starts over, with nothing typed. For a page opened anew.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.confirming = false;
        self.search.update(cx, |search, cx| search.set_text("", cx));
    }

    /// What a button asks the shell for.
    fn send(&self, ask: ArchiveAsk) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let on_intent = self.on_intent.clone();
        move |_, window, cx| {
            if let Some(on_intent) = &on_intent {
                on_intent(Intent::Archive(ask.clone()), window, cx);
            }
        }
    }

    fn row(&self, tab: &archive::ArchivedTab, divided: bool, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let id = tab.id as usize;
        let site = address::site_of(&tab.url);
        let icon = match self.icons.get(site) {
            Some(icon) => img(icon.clone())
                .flex_none()
                .size(px(SITE_ICON))
                .rounded(px(3.))
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => Icon::new(IconName::Globe)
                .size(px(SITE_ICON))
                .color(colors.ink_3)
                .into_any_element(),
        };
        // The title brings the tab back, as a link would open it.
        let name = div()
            .id(("archived-name", id))
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|name| name.underline())
            .on_click(self.send(ArchiveAsk::Restore(tab.id)))
            .child(SharedString::from(tab.name().to_string()));
        let why = match tab.why {
            Why::Unseen => "Archived",
            Why::Closed => "Closed",
        };
        let about = [site, tab.space.as_str(), why]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let small = |name: (&'static str, usize), icon: IconName, tip: &'static str| {
            Button::new(name)
                .icon(icon)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted()
                .tooltip(tip, None::<SharedString>)
        };
        let restore = small(
            ("restore-archived", id),
            IconName::ArrowCounterClockwise,
            "Restore tab",
        )
        .on_click(self.send(ArchiveAsk::Restore(tab.id)));
        let forget = small(("forget-archived", id), IconName::X, "Remove from archive")
            .on_click(self.send(ArchiveAsk::Forget(tab.id)));
        CardBody::new()
            .divided(divided)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .child(icon)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(tokens::SPACE_1))
                            .child(name)
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child(about),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_2)
                            .child(self.clock.hour_of(tab.at)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(2.))
                            .child(restore)
                            .child(forget),
                    ),
            )
            .into_any_element()
    }
}

/// What the page says of what comes to it, and for how long.
fn kept_for(after: ArchiveAfter) -> String {
    let days = archive::KEPT_FOR / (24 * 60 * 60);
    match after {
        ArchiveAfter::Never => format!("Tabs you close stay here for {days} days."),
        after => format!(
            "Tabs you close, and tabs left unseen for {}, stay here for {days} days.",
            after.label()
        ),
    }
}

impl Render for ArchivePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.weak_entity();
        let kept = self.archive.len();
        let empty = self.archive.is_empty();
        let mut header = PageHeader::new("Archived tabs").description(kept_for(self.after));
        if !empty {
            header = header.action(
                Button::new("clear-archive")
                    .icon(IconName::Trash)
                    .label("Clear archive")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.confirming = true;
                        cx.notify();
                    })),
            );
        }
        let query = self.search.read(cx).text().to_string();
        let days = self.archive.days(&query, &self.clock);
        let mut children = vec![header.into_any_element()];
        if !empty {
            children.push(
                InputGroup::new("archive-search", self.search.clone())
                    .start(IconName::MagnifyingGlass)
                    .into_any_element(),
            );
        }
        if days.is_empty() {
            let (title, hint) = if empty {
                ("No archived tabs", "Tabs you close appear here.")
            } else {
                ("No tabs match", "Try another word.")
            };
            children.push(
                Card::new()
                    .child(
                        CardBody::new().child(
                            EmptyState::new(title)
                                .hint(hint)
                                .icon(IconName::Stack)
                                .size(EmptyStateSize::Block),
                        ),
                    )
                    .into_any_element(),
            );
        }
        for day in &days {
            let last = day.tabs.len() - 1;
            children.push(
                Card::new()
                    .title(self.clock.day_name(day.day))
                    .children(
                        day.tabs
                            .iter()
                            .enumerate()
                            .map(|(place, tab)| self.row(tab, place < last, cx)),
                    )
                    .into_any_element(),
            );
        }
        let confirm = AlertDialog::new("confirm-clear-archive", self.confirming)
            .title("Clear archive?")
            .description(clearing_does(kept))
            .action("Clear archive")
            .danger()
            .on_cancel({
                let page = page.clone();
                move |_, cx| {
                    page.update(cx, |page, cx| {
                        page.confirming = false;
                        cx.notify();
                    })
                    .ok();
                }
            })
            .on_action({
                let on_intent = self.on_intent.clone();
                move |window, cx| {
                    page.update(cx, |page, cx| {
                        page.confirming = false;
                        cx.notify();
                    })
                    .ok();
                    if let Some(on_intent) = &on_intent {
                        on_intent(Intent::Archive(ArchiveAsk::Clear), window, cx);
                    }
                }
            });
        div()
            .size_full()
            .child(built_in_page::column("archive-page", children))
            .child(confirm)
    }
}

/// What the user is told before the archive is forgotten.
fn clearing_does(kept: usize) -> String {
    let tabs = match kept {
        1 => "1 tab".to_string(),
        tabs => format!("{tabs} tabs"),
    };
    format!("This deletes {tabs} from the archive. You can't undo this.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_says_what_comes_to_it_and_for_how_long() {
        assert_eq!(
            kept_for(ArchiveAfter::Never),
            "Tabs you close stay here for 30 days."
        );
        assert_eq!(
            kept_for(ArchiveAfter::AWeek),
            "Tabs you close, and tabs left unseen for 1 week, stay here for 30 days."
        );
        assert_eq!(
            clearing_does(1),
            "This deletes 1 tab from the archive. You can't undo this."
        );
    }
}
