//! The blocker on the page in view: what it refused there, and switches for
//! what it does on this site.
//!
//! The panel is a popover that drops from whatever opens it. It shows the
//! settings it is given and reports each change as an [`Intent`]: the shell
//! applies it and loads the page again, under the new rule.

use crate::{
    blocking_figures::grouped,
    shell::{Intent, IntentHandler},
};
use blocker::{Category, Tally};
use browser_core::{Command, Settings, address};
use fndn::{ActiveTheme as _, Button, ButtonSize, Popover, Shape, Switch, SwitchSize, tokens};
use gpui::{
    App, IntoElement, ParentElement as _, Pixels, Point, RenderOnce, Styled as _, Window, div, px,
};

const WIDTH: f32 = 280.;
/// The height of a row: that of a control of the working size.
const ROW: f32 = 28.;

#[derive(IntoElement)]
pub struct BlockingPanel {
    open: bool,
    offset: Point<Pixels>,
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

    /// Where the blocker stands on this page, in a sentence.
    fn summary(&self) -> String {
        let exempt = self.settings.exempts(&self.url);
        match self.refused.counts().total() {
            _ if !self.settings.blocking => "The blocker is turned off.".to_string(),
            _ if exempt => "The blocker leaves this site alone.".to_string(),
            0 => "Nothing was refused on this page.".to_string(),
            1 => "1 request was refused on this page.".to_string(),
            refused => format!("{} requests were refused on this page.", grouped(refused)),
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

        // A row of the panel: what it is about, and its switch at the end.
        let row = |label: &'static str, live: bool| {
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .h(px(ROW))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        // What cannot be switched is told more quietly.
                        .text_color(if live { colors.ink } else { colors.ink_3 })
                        .child(label),
                )
        };
        let mut rows = vec![
            row("Block on this site", on).child(
                Switch::new("block-here", at_work)
                    .size(SwitchSize::Sm)
                    .disabled(!on)
                    .on_change(self.change(|settings, url, on| settings.set_exempt(url, !on))),
            ),
            // The kinds of things blocked are another matter than the site.
            div()
                .my(px(tokens::SPACE_1))
                .h(px(1.))
                .flex_none()
                .bg(colors.line_soft),
        ];
        // A category that is let through everywhere has nothing to switch here.
        for category in self.settings.blocked().iter() {
            let blocked = at_work && !self.settings.lets_through(&self.url, category);
            let refused = counts.of(category);
            rows.push(
                row(category.label(), at_work)
                    // How much of it was refused on this page.
                    .children((refused > 0).then(|| {
                        div()
                            .flex_none()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_2)
                            .child(grouped(refused))
                    }))
                    .child(
                        Switch::new(("block-category-here", category as usize), blocked)
                            .size(SwitchSize::Sm)
                            .disabled(!at_work)
                            .on_change(self.change(move |settings, url, on| {
                                settings.set_let_through(url, category, !on)
                            })),
                    ),
            );
        }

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

        // Under the button that opens it, which stands at the end of the
        // address field. It is put together as fndn's own popovers are: a
        // title, a line under it, a column of rows and, last, a quiet
        // button of the working size at the start of the column.
        Popover::new("blocking-panel", self.open)
            .end()
            .offset(self.offset)
            .width(px(WIDTH))
            .title(address::site_of(&self.url).to_string())
            .description(self.summary())
            .on_dismiss(dismiss)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(tokens::SPACE_3))
                    .pt(px(tokens::SPACE_1))
                    .child(div().flex().flex_col().w_full().children(rows))
                    .child(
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
