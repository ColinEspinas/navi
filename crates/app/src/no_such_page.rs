//! What a tab shows at an `about:` address that names none of the
//! browser's pages, as `about:nothing`: that there is no such page, at the
//! address typed, and the pages there are, each a button away. Never a
//! blank page from the engine, which is never sent such an address.

use crate::{
    built_in_page,
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{BuiltIn, address, settings_sections::Section};
use fndn::{Button, ButtonSize, Card, CardBody, EmptyState, EmptyStateSize, IconName, Shape};
use gpui::{App, IntoElement, ParentElement as _, RenderOnce, SharedString, Window};

/// The pages listed, in this order: those people go to by address.
const PAGES: [BuiltIn; 6] = [
    BuiltIn::Settings,
    BuiltIn::History,
    BuiltIn::Downloads,
    BuiltIn::Passwords,
    BuiltIn::Mods,
    BuiltIn::Apps,
];

#[derive(IntoElement)]
pub struct NoSuchPage {
    /// The address the tab is on, as it was typed.
    url: SharedString,
    on_intent: IntentHandler,
}

impl NoSuchPage {
    pub fn new(url: &str, on_intent: IntentHandler) -> Self {
        Self {
            url: url.to_string().into(),
            on_intent,
        }
    }
}

/// What the row of `page` says of its address. The settings say their
/// sections' too.
fn addresses(page: BuiltIn) -> String {
    match page {
        BuiltIn::Settings => {
            let sections: Vec<String> = Section::ALL
                .iter()
                .filter(|section| **section != Section::General)
                .map(|section| section.url().replacen(page.url(), "", 1))
                .collect();
            format!("{}, {}", page.url(), sections.join(", "))
        }
        page => page.url().to_string(),
    }
}

impl RenderOnce for NoSuchPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let message = Card::new().child(
            CardBody::new().child(
                EmptyState::new("No such page")
                    .hint(format!("Nothing is at {}.", address::display(&self.url)))
                    .icon(IconName::File)
                    .size(EmptyStateSize::Block),
            ),
        );
        let rows = PAGES
            .into_iter()
            .map(|page| {
                let on_intent = self.on_intent.clone();
                SettingRow::new(
                    page.title(),
                    addresses(page),
                    Button::new(SharedString::from(format!(
                        "no-such-page-open-{}",
                        page.url()
                    )))
                    .label("Open")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::Go(page.url().to_string()), window, cx)
                    }),
                )
            })
            .collect();
        built_in_page::column(
            window,
            cx,
            "no-such-page",
            vec![
                message.into_any_element(),
                built_in_page::card(Card::new().title("Pages"), rows),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_listed_are_at_their_addresses() {
        for page in PAGES {
            assert_eq!(BuiltIn::of(page.url()), Some(page));
            assert!(addresses(page).starts_with(page.url()));
        }
        assert_eq!(
            addresses(BuiltIn::Settings),
            "about:settings, /search, /appearance, /privacy, /agents, /shortcuts"
        );
    }
}
