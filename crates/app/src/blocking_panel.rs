//! The blocker on the page in view: what it refused there, and switches for
//! what it does on this site.
//!
//! The panel is a popover that drops from whatever opens it. It shows the
//! settings it is given and reports each change as an [`Intent`]: the shell
//! applies it and loads the page again, under the new rule.

use crate::{
    blocking_figures::{Hosts, Legend, Shares, Total},
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use blocker::{Category, Tally};
use browser_core::{Command, Settings, address};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, CardBody, CardFooter, CardHeader, Collapsible, Popover,
    Shape, Switch, SwitchSize, tokens,
};
use gpui::{
    App, IntoElement, ParentElement as _, Pixels, Point, RenderOnce, SharedString, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

/// A little wider than the sidebar's field, which it opens under: the
/// figure and its words fit on one line. It reaches over the page there.
const WIDTH: f32 = 264.;
/// How many of the hosts refused on the page are named.
const HOSTS_NAMED: usize = 5;

#[derive(IntoElement)]
pub struct BlockingPanel {
    open: bool,
    offset: Point<Pixels>,
    /// It drops from the start of what opens it, and widens towards its
    /// end: for a field narrower than the panel.
    from_start: bool,
    /// The address of the page in view.
    url: String,
    settings: Settings,
    /// What was refused to the page since it was last fetched.
    refused: Tally,
    on_intent: IntentHandler,
}

impl BlockingPanel {
    pub fn new(
        open: bool,
        url: &str,
        settings: &Settings,
        refused: Tally,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            open,
            offset: Point::default(),
            from_start: false,
            url: url.to_string(),
            settings: settings.clone(),
            refused,
            on_intent,
        }
    }

    /// How far from the top left corner of what holds it the panel drops.
    pub fn offset(mut self, offset: Point<Pixels>) -> Self {
        self.offset = offset;
        self
    }

    /// Drops from the start of what opens it rather than from its end.
    pub fn at_start(mut self, at_start: bool) -> Self {
        self.from_start = at_start;
        self
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// What a switch calls when it is turned: the settings are changed by
    /// `edit`, for the site of the page, and handed to the shell.
    fn change(
        &self,
        edit: impl Fn(&mut Settings, &str, bool) + 'static,
    ) -> impl Fn(bool, &mut Window, &mut App) + 'static {
        let (settings, url, on_intent) = (
            self.settings.clone(),
            self.url.clone(),
            self.on_intent.clone(),
        );
        move |on, window, cx| {
            let mut changed = settings.clone();
            edit(&mut changed, &url, on);
            on_intent(Intent::ChangeBlockingHere(changed), window, cx);
        }
    }

    /// Why there are no figures for this page, in a sentence.
    fn nothing_to_show(&self) -> &'static str {
        if !self.settings.blocking {
            "Blocking is off."
        } else if self.settings.exempts(&self.url) {
            "Blocking is off for this site."
        } else {
            "Nothing blocked on this page."
        }
    }
}

impl RenderOnce for BlockingPanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let counts = self.refused.counts();
        let on = self.settings.blocking;
        let exempt = self.settings.exempts(&self.url);
        let at_work = on && !exempt;

        // What was refused on this page, as the settings show what was
        // refused in all: the figure, the share of each category, and who.
        let every_host = self.refused.top_hosts(usize::MAX);
        let refused_hosts = every_host.len();
        let hosts: Vec<(SharedString, u64)> = every_host
            .into_iter()
            .take(HOSTS_NAMED)
            .map(|(host, count)| (SharedString::from(host.to_string()), count))
            .collect();
        let figures = if counts.total() == 0 {
            div()
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.ink_2)
                .child(self.nothing_to_show())
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SPACE_3))
                .child(Total::new(counts.total()))
                .child(Shares::new(counts))
                .child(Legend::new(counts))
        };
        // Who was refused most: a detail, folded until it is asked for.
        let most = (!hosts.is_empty()).then(|| {
            // All of them are counted, the first few named.
            let named = match refused_hosts {
                1 => "1 host".to_string(),
                hosts => format!("{hosts} hosts"),
            };
            div().border_b_1().border_color(colors.line_soft).child(
                Collapsible::new("blocking-panel-hosts", "Most blocked")
                    .meta(named)
                    .inset(tokens::SPACE_3)
                    .child(Hosts::new(hosts).stacked()),
            )
        });

        // The switches, as the rows of a card of settings.
        let mut rows = vec![SettingRow::named(
            "Block on this site",
            Switch::new("block-here", at_work)
                .size(SwitchSize::Sm)
                .disabled(!on)
                .on_change(self.change(|settings, url, on| settings.set_exempt(url, !on))),
        )];
        // A category that is let through everywhere has nothing to switch here.
        for category in self.settings.blocked().iter() {
            let blocked = at_work && !self.settings.lets_through(&self.url, category);
            rows.push(SettingRow::named(
                category.label(),
                Switch::new(("block-category-here", category as usize), blocked)
                    .size(SwitchSize::Sm)
                    .disabled(!at_work)
                    .on_change(self.change(move |settings, url, on| {
                        settings.set_let_through(url, category, !on)
                    })),
            ));
        }

        let last = rows.len() - 1;
        let open_settings = {
            let on_intent = self.on_intent.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(Command::OpenSettings), window, cx)
            }
        };
        let dismiss = {
            let on_intent = self.on_intent.clone();
            move |window: &mut Window, cx: &mut App| {
                on_intent(Intent::DismissBlockingPanel, window, cx)
            }
        };

        // Under the address field, whose end has the button that opens it:
        // its end on the field's, or, under a field narrower than itself,
        // its start on the field's. It is a card as those of the settings
        // are: a header, what was refused, a row for each switch, and its
        // one action in the footer.
        Popover::new("blocking-panel", self.open)
            .takes_keys(true)
            .when(!self.from_start, Popover::end)
            .flush()
            .offset(self.offset)
            .width(px(WIDTH))
            .on_dismiss(dismiss)
            .child(CardHeader::new("Blocker").description(address::site_of(&self.url).to_string()))
            .child(CardBody::new().divided(true).child(figures))
            .children(most)
            // The footer draws the line over it: the last row needs none.
            .children(
                rows.into_iter()
                    .enumerate()
                    .map(|(place, row)| row.dense().divided(place < last)),
            )
            .child(
                CardFooter::new().child(
                    Button::new("blocker-settings")
                        .label("Blocker settings")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(open_settings),
                ),
            )
    }
}

/// Whether the blocker is at work on the page at `url`: on, and not told to
/// leave its site alone.
pub fn at_work(settings: &Settings, url: &str) -> bool {
    !settings.blocked_on(url).is_empty()
}

/// The names of what the blocker keeps out everywhere, for a sentence:
/// "ads and trackers".
pub fn kept_out(settings: &Settings) -> String {
    let names: Vec<String> = settings
        .blocked()
        .iter()
        .map(|category: Category| category.label().to_lowercase())
        .collect();
    match names.as_slice() {
        [] => "nothing".to_string(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_out_is_said_as_a_list() {
        let mut settings = Settings::default();
        assert_eq!(kept_out(&settings), "ads and trackers");
        settings.set_blocked(Category::Annoyances, true);
        assert_eq!(kept_out(&settings), "ads, trackers and annoyances");
        settings.set_blocked(Category::Ads, false);
        settings.set_blocked(Category::Annoyances, false);
        assert_eq!(kept_out(&settings), "trackers");
        settings.set_blocked(Category::Trackers, false);
        assert_eq!(kept_out(&settings), "nothing");
    }
}
