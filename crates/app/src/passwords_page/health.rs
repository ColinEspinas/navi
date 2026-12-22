//! What is wrong with the passwords on this device, on a page of its own
//! inside the passwords page: found in a breach, reused, easy to guess, with
//! the way to change each on its site, and those the user said to leave.

use super::{PasswordsPage, View, back, controls, small_button, spinner};
use crate::{built_in_page::card, setting_row::SettingRow, shell::Intent};
use browser_core::passwords::{
    health::{Finding, Flaw},
    manager::Entry,
};
use fndn::{
    ActiveTheme as _, Button, ButtonVariant, Card, Collapsible, EmptyState, EmptyStateSize,
    IconName, PageHeader, Switch, tokens,
};
use gpui::{
    AnyElement, App, Context, FontWeight, IntoElement, ParentElement as _, SharedString,
    Styled as _, div, prelude::FluentBuilder as _, px,
};

/// The height of a row of two lines.
pub(super) const TALL_ROW: f32 = 48.;

/// The name of the card of those with `flaw`, and why it matters.
fn named(flaw: Flaw) -> (&'static str, &'static str) {
    match flaw {
        Flaw::Breached => ("Found in a breach", "Change these first."),
        Flaw::Reused => (
            "Reused",
            "If one site leaks the password, the others open too.",
        ),
        Flaw::Weak => ("Weak", "Easy to guess."),
    }
}

/// How many logins have each flaw, in a line: `None` with none.
pub(super) fn summed(findings: &[Finding]) -> Option<String> {
    let said: Vec<String> = Flaw::ALL
        .into_iter()
        .filter_map(|flaw| {
            let count = findings
                .iter()
                .filter(|found| found.flaw == flaw && !found.dismissed)
                .count();
            let what = match flaw {
                Flaw::Breached => "found in a breach",
                Flaw::Reused => "reused",
                Flaw::Weak => "weak",
            };
            (count > 0).then(|| format!("{count} {what}"))
        })
        .collect();
    (!said.is_empty()).then(|| said.join(" · "))
}

impl PasswordsPage {
    pub(super) fn dismiss(
        &mut self,
        entry: &Entry,
        flaw: Flaw,
        dismissed: bool,
        cx: &mut Context<Self>,
    ) {
        self.passwords.update(cx, |passwords, cx| {
            passwords.dismiss_flaw(entry, flaw, dismissed, cx)
        });
    }

    /// The row of the page that says how the passwords on this device
    /// stand: none without a login there.
    pub(super) fn health_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let passwords = self.passwords.read(cx);
        if passwords
            .side(browser_core::passwords::manager::ManagerId::Local)
            .entries
            .is_empty()
        {
            return None;
        }
        // There from the start, for what is under it not to move.
        let hint = match passwords.findings() {
            Some(findings) => {
                summed(findings).unwrap_or_else(|| self.nothing_wrong(cx).to_string())
            }
            None => "Checking…".to_string(),
        };
        let show = small_button("review-health", "Review")
            .on_click(cx.listener(|view, _, _, cx| view.go(View::Health, cx)));
        Some(card(
            Card::new(),
            vec![SettingRow::new("Password health", hint, show)],
        ))
    }

    /// What is said with nothing found: never that no breach has a password
    /// that was not asked about.
    fn nothing_wrong(&self, cx: &App) -> &'static str {
        let passwords = self.passwords.read(cx);
        if passwords.is_asking_breaches() {
            "Checking for breaches…"
        } else if !self.settings.check_breached_passwords {
            "None reused or weak. Breaches aren't checked."
        } else if passwords.breaches_unknown() {
            "None reused or weak. Breaches couldn't be checked."
        } else {
            "No problems found"
        }
    }

    pub(super) fn health(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let findings = self
            .passwords
            .read(cx)
            .findings()
            .unwrap_or_default()
            .to_vec();
        let mut children = vec![
            back(cx),
            PageHeader::new("Password health")
                .description(
                    "For the logins on this device. 1Password and Bitwarden check their own.",
                )
                .into_any_element(),
        ];
        let (dismissed, open): (Vec<_>, Vec<_>) =
            findings.into_iter().partition(|found| found.dismissed);
        for flaw in Flaw::ALL {
            let of_it: Vec<&Finding> = open.iter().filter(|found| found.flaw == flaw).collect();
            if of_it.is_empty() {
                continue;
            }
            let (title, why) = named(flaw);
            let last = of_it.len() - 1;
            let rows: Vec<AnyElement> = of_it
                .into_iter()
                .enumerate()
                .map(|(place, found)| self.finding(found, place == last, cx))
                .collect();
            children.push(
                Card::new()
                    .title(title)
                    .description(why)
                    .children(rows)
                    .into_any_element(),
            );
        }
        if open.is_empty() {
            children.push(
                Card::new()
                    .child(
                        EmptyState::new(self.nothing_wrong(cx))
                            .icon(IconName::CheckCircle)
                            .size(EmptyStateSize::Block),
                    )
                    .into_any_element(),
            );
        }
        if !dismissed.is_empty() {
            let last = dismissed.len() - 1;
            let rows: Vec<AnyElement> = dismissed
                .iter()
                .enumerate()
                .map(|(place, found)| self.finding(found, place == last, cx))
                .collect();
            children.push(
                Card::new()
                    .child(
                        Collapsible::new("dismissed-flaws", "Dismissed")
                            .meta(dismissed.len().to_string())
                            .inset(tokens::SPACE_3)
                            .children(rows),
                    )
                    .into_any_element(),
            );
        }
        children.push(self.breach_setting(cx));
        children
    }

    fn breach_setting(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let on = self.settings.check_breached_passwords;
        let passwords = self.passwords.read(cx);
        let asking = passwords.is_asking_breaches();
        let problem = (on && passwords.breaches_unknown())
            .then_some("Some passwords couldn't be checked. They're checked again next time.");
        let switch = Switch::new("check-breaches", on).on_change(move |on, window, cx| {
            let _ = view.update(cx, |view, cx| {
                view.change_settings(
                    |settings| settings.check_breached_passwords = on,
                    window,
                    cx,
                );
                if on {
                    view.ask_breaches(cx);
                }
            });
        });
        card(
            Card::new(),
            vec![
                SettingRow::new(
                    "Check for breached passwords",
                    "Asks Have I Been Pwned when this page opens, once a week for each password. \
                     Only 5 characters of its fingerprint (SHA-1) are sent, never the password.",
                    controls(asking.then(|| spinner("asking-breaches")), Some(switch)),
                )
                .problem(problem),
            ],
        )
    }

    fn finding(&self, found: &Finding, last: bool, cx: &mut Context<Self>) -> AnyElement {
        let entry = found.entry.clone();
        let (flaw, dismissed) = (found.flaw, found.dismissed);
        let mut about = match entry.username.as_str() {
            "" => "No username".to_string(),
            username => username.to_string(),
        };
        if dismissed {
            about = format!("{about} · {}", named(flaw).0);
        } else if flaw == Flaw::Reused {
            about = match found.others {
                1 => format!("{about} · same as 1 other"),
                others => format!("{about} · same as {others} others"),
            };
        }
        let key = format!("{flaw:?}-{}", entry.id);
        let change = self.change_password(&entry, &key, cx);
        let toggled = entry.clone();
        let toggle = small_button(
            SharedString::from(format!("dismiss-{key}")),
            if dismissed { "Restore" } else { "Dismiss" },
        )
        .variant(ButtonVariant::Ghost)
        .on_click(cx.listener(move |view, _, _, cx| {
            view.dismiss(&toggled, flaw, !dismissed, cx);
        }));
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_1))
            .child(change)
            .child(toggle);
        self.two_lines(&entry, about, actions, last, cx)
    }

    /// A row of a login on two lines, with what can be done with it.
    pub(super) fn two_lines(
        &self,
        entry: &Entry,
        about: String,
        actions: impl IntoElement,
        last: bool,
        cx: &App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .min_h(px(TALL_ROW))
            .px(px(tokens::SPACE_3))
            .text_size(px(tokens::TEXT_SM))
            .when(!last, |row| row.border_b_1().border_color(colors.line_soft))
            .child(self.icon(entry, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink)
                            .child(entry.title.clone()),
                    )
                    .child(div().truncate().text_color(colors.ink_2).child(about)),
            )
            .child(actions)
            .into_any_element()
    }

    /// The button that opens the page `entry`'s site changes passwords on.
    pub(super) fn change_password(
        &self,
        entry: &Entry,
        key: &str,
        cx: &mut Context<Self>,
    ) -> Button {
        let origin = entry.origins.first().cloned();
        let finding = self.finding_page.as_deref() == Some(entry.id.as_str());
        let id = entry.id.clone();
        small_button(
            SharedString::from(format!("change-{key}")),
            "Change password",
        )
        .icon(IconName::ArrowSquareOut)
        .disabled(origin.is_none() || finding)
        .on_click(cx.listener(move |view, _, window, cx| {
            let (Some(origin), Some(browser)) = (origin.clone(), view.browser.upgrade()) else {
                return;
            };
            view.finding_page = Some(id.clone());
            cx.notify();
            let engine = browser.read(cx).engine().clone();
            let finding = view.passwords.update(cx, |passwords, cx| {
                passwords.change_page(engine, origin, cx)
            });
            cx.spawn_in(window, async move |view, cx| {
                let page = finding.await;
                let _ = view.update_in(cx, |view, window, cx| {
                    view.finding_page = None;
                    view.intend(Intent::OpenInNewTab(page), window, cx);
                    cx.notify();
                });
            })
            .detach();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::passwords::manager::ManagerId;

    #[test]
    fn the_flaws_are_counted_without_those_dismissed() {
        let found = |flaw, dismissed| Finding {
            entry: Entry {
                manager: ManagerId::Local,
                id: String::new(),
                vault: None,
                title: String::new(),
                username: String::new(),
                origins: Vec::new(),
            },
            flaw,
            others: 0,
            dismissed,
        };
        assert_eq!(summed(&[]), None);
        assert_eq!(summed(&[found(Flaw::Weak, true)]), None);
        assert_eq!(
            summed(&[
                found(Flaw::Weak, false),
                found(Flaw::Breached, false),
                found(Flaw::Weak, false),
                found(Flaw::Reused, true),
            ]),
            Some("1 found in a breach · 2 weak".into())
        );
    }
}
