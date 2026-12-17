//! The privacy report: what the blocker kept out since it started counting.
//! How much, of which kind, on which of the last days, and from which
//! hosts. It names the hosts refused, never the pages the user was on.
//!
//! The page shows what the shell gives it. What the blocker does is chosen
//! in the settings, which a button of the page opens.

use crate::{
    blocking::{Blocking, Status},
    blocking_figures::{Days, Hosts, Legend, Shares, Total},
    blocking_panel::kept_out,
    built_in_page::{self, card},
    setting_row::SettingRow,
    settings_page::Section,
    shell::{Forgetting, Intent, IntentHandler},
};
use blocker::Ledger;
use browser_core::{Command, Settings, calendar::Clock};
use fndn::{
    Button, ButtonSize, ButtonVariant, Card, CardBody, EmptyState, EmptyStateSize, IconName,
    PageHeader, Shape, tokens,
};
use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Window, div, px,
};

/// How many days the count of refusals is drawn for.
const DAYS_DRAWN: usize = 30;
/// How many of the hosts refused most are named.
const HOSTS_NAMED: usize = 8;

#[derive(IntoElement)]
pub struct PrivacyReportPage {
    settings: Settings,
    status: Status,
    /// The names of the filter lists followed.
    lists: Vec<&'static str>,
    /// Everything refused since counting began.
    ledger: Ledger,
    clock: Clock,
    on_intent: IntentHandler,
}

impl PrivacyReportPage {
    pub fn new(
        settings: &Settings,
        blocking: &Blocking,
        clock: Clock,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            settings: settings.clone(),
            status: blocking.status(),
            lists: blocking.lists().map(|list| list.name).collect(),
            ledger: blocking.ledger(),
            clock,
            on_intent,
        }
    }

    /// What the blocker is doing, in a sentence under the page's title.
    fn summary(&self) -> String {
        summary(self.status, &kept_out(&self.settings), &self.lists)
    }

    /// What stands in place of the figures while there are none: a way to
    /// turn the blocker on, when it is off.
    fn nothing_yet(&self) -> AnyElement {
        let empty = if self.settings.blocking {
            EmptyState::new("Nothing blocked yet")
                .hint("Ads and trackers Navi blocks show up here.")
        } else {
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            EmptyState::new("The blocker is off")
                .hint("Turn it on to block ads and trackers.")
                .action(
                    Button::new("turn-blocker-on")
                        .label("Turn on")
                        .variant(ButtonVariant::Primary)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| {
                            let mut changed = settings.clone();
                            changed.blocking = true;
                            on_intent(Intent::ChangeSettings(changed), window, cx);
                        }),
                )
        };
        Card::new()
            .child(
                CardBody::new().child(empty.icon(IconName::ChartBar).size(EmptyStateSize::Block)),
            )
            .into_any_element()
    }

    /// The cards of the figures: the total and its shares, the last days,
    /// the hosts refused most, and the way to start counting over.
    fn figures(&self) -> Vec<AnyElement> {
        let all = self.ledger.all();
        let today = self.clock.today();
        let days = self
            .ledger
            .last_days(today, DAYS_DRAWN)
            .into_iter()
            .map(|(day, counts)| {
                let date = if day == today {
                    "Today".to_string()
                } else {
                    self.clock.date(day)
                };
                (SharedString::from(date), counts)
            })
            .collect();
        let hosts = all
            .top_hosts(HOSTS_NAMED)
            .into_iter()
            .map(|(host, count)| (SharedString::from(host.to_string()), count))
            .collect();
        let blocked = match self.ledger.since() {
            Some(since) => Card::new()
                .title("Blocked")
                .description(format!("Since {}", self.clock.date(since))),
            None => Card::new().title("Blocked"),
        };
        let block = || div().flex().flex_col().gap(px(tokens::SPACE_3));
        let on_intent = self.on_intent.clone();
        vec![
            blocked
                .child(
                    CardBody::new().child(
                        block()
                            .child(Total::new(all.counts().total()))
                            .child(Shares::new(all.counts()))
                            .child(Legend::new(all.counts())),
                    ),
                )
                .into_any_element(),
            Card::new()
                .title("Last 30 days")
                .child(CardBody::new().child(Days::new(days)))
                .into_any_element(),
            Card::new()
                .title("Blocked most")
                .child(CardBody::new().child(Hosts::new(hosts)))
                .into_any_element(),
            card(
                Card::new(),
                vec![SettingRow::new(
                    "Reset report",
                    "Start counting again from zero.",
                    Button::new("forget-blocking-counts")
                        .label("Reset")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| {
                            on_intent(Intent::AskToForget(Forgetting::BlockingCounts), window, cx)
                        }),
                )],
            ),
        ]
    }
}

impl RenderOnce for PrivacyReportPage {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on_intent = self.on_intent.clone();
        let header = PageHeader::new("Privacy report")
            .description(self.summary())
            .action(
                Button::new("blocker-settings")
                    .icon(IconName::Gear)
                    .label("Blocker settings")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::ShowSettingsSection(Section::Privacy), window, cx);
                        on_intent(Intent::Run(Command::OpenSettings), window, cx);
                    }),
            );
        let mut children = vec![header.into_any_element()];
        if self.ledger.all().counts().total() == 0 {
            children.push(self.nothing_yet());
        } else {
            children.extend(self.figures());
        }
        built_in_page::column("privacy-report-page", children)
    }
}

/// What the blocker is doing, with `kept_out` what it keeps out and
/// `lists` the names of the lists it follows.
fn summary(status: Status, kept_out: &str, lists: &[&str]) -> String {
    let lists = match lists {
        [] => "no list".to_string(),
        [one] => (*one).to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    match status {
        Status::Off => "The blocker is off.".to_string(),
        Status::Preparing => "Getting the filter lists…".to_string(),
        Status::Following { .. } => format!("Blocking {kept_out} with {lists}."),
        Status::Unavailable => {
            "Navi couldn't download the filter lists. Nothing is blocked.".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_what_is_blocked_and_the_lists() {
        let following = Status::Following { fetched: None };
        assert_eq!(
            summary(following, "ads and trackers", &["EasyList", "EasyPrivacy"]),
            "Blocking ads and trackers with EasyList and EasyPrivacy."
        );
        assert_eq!(
            summary(following, "ads", &["A", "B", "C"]),
            "Blocking ads with A, B and C."
        );
        assert_eq!(summary(Status::Off, "ads", &["A"]), "The blocker is off.");
    }
}
