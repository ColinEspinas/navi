//! What the blocker refused, drawn: the shares of the categories as a thin
//! bar with its legend, the count of each of the last days as columns, and
//! who was refused most as bars.
//!
//! Each category keeps one colour everywhere. The three were checked
//! together, on the light and on the dark surface, for readers who do not
//! tell all colours apart: a legend names them all the same, and text is
//! never in a category's colour.

use blocker::{Category, Counts};
use fndn::{ActiveTheme as _, Tooltip, tokens};
use gpui::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Rgba,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px, relative,
};

/// How thick the bar of the shares and the bars of the hosts are.
const BAR: f32 = 8.;
/// What parts two marks that touch: the surface shows through.
const GAP: f32 = 2.;
/// How round the end of a bar or a column is where its value ends.
const END: f32 = 4.;
const PLOT_HEIGHT: f32 = 112.;
const COLUMN_WIDTH: f32 = 12.;
const AXIS_WIDTH: f32 = 36.;
const HOST_WIDTH: f32 = 220.;

/// The colour that stands for a category.
pub fn category_color(category: Category, cx: &App) -> Rgba {
    let colors = cx.theme().colors();
    match category {
        Category::Ads => colors.tag_blue,
        // The deeper of fndn's two yellows, in both modes: the lighter one
        // is too light for a mark on the dark surface.
        Category::Trackers => tokens::LIGHT.tag_yellow,
        Category::Annoyances => colors.tag_purple,
    }
}

/// A count with its thousands set apart: 12,480.
pub fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// A count as an axis says it: in full under 10,000, then 12K, 1.5M.
fn compact(count: u64) -> String {
    let short = |value: f64, unit: &str| {
        if value.fract() == 0. || value >= 100. {
            format!("{value:.0}{unit}")
        } else {
            format!("{value:.1}{unit}")
        }
    };
    match count {
        0..10_000 => grouped(count),
        10_000..1_000_000 => short(count as f64 / 1_000., "K"),
        _ => short(count as f64 / 1_000_000., "M"),
    }
}

/// The value an axis ends at for columns as tall as `most`: a round number,
/// and an even one, so that half of it is round too.
fn ceiling(most: u64) -> u64 {
    let mut scale = 1;
    loop {
        for step in [2, 4, 6, 8, 10] {
            if step * scale >= most {
                return step * scale;
            }
        }
        scale *= 10;
    }
}

/// What was refused in a few words: "12 ads, 3 trackers".
pub fn in_words(counts: Counts) -> String {
    let parts: Vec<String> = Category::ALL
        .into_iter()
        .filter(|category| counts.of(*category) > 0)
        .map(|category| {
            format!(
                "{} {}",
                grouped(counts.of(category)),
                category.label().to_lowercase()
            )
        })
        .collect();
    if parts.is_empty() {
        "nothing".to_string()
    } else {
        parts.join(", ")
    }
}

/// How many requests were refused, as the figure a card leads with.
#[derive(IntoElement)]
pub struct Total {
    count: u64,
}

impl Total {
    pub fn new(count: u64) -> Self {
        Self { count }
    }
}

impl RenderOnce for Total {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .flex()
            .items_baseline()
            .gap(px(tokens::SPACE_2))
            .child(
                div()
                    .text_size(px(28.))
                    .line_height(px(32.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(grouped(self.count)),
            )
            .child(
                div()
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(cx.theme().colors().ink_2)
                    .child(if self.count == 1 {
                        "request refused"
                    } else {
                        "requests refused"
                    }),
            )
    }
}

/// The shares of the categories in what was refused: one thin bar, a part
/// for each category.
#[derive(IntoElement)]
pub struct Shares {
    counts: Counts,
}

impl Shares {
    pub fn new(counts: Counts) -> Self {
        Self { counts }
    }
}

impl RenderOnce for Shares {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let bar = div().flex().w_full().h(px(BAR)).gap(px(GAP));
        if self.counts.total() == 0 {
            // Nothing to share out: the track alone.
            return bar.child(
                div()
                    .flex_1()
                    .rounded(px(tokens::RADIUS_PILL))
                    .bg(cx.theme().colors().inset),
            );
        }
        bar.children(
            Category::ALL
                .into_iter()
                .filter(|category| self.counts.of(*category) > 0)
                .map(|category| {
                    let mut part = div()
                        .h_full()
                        // A share too small to see is still there.
                        .min_w(px(BAR))
                        .flex_basis(px(0.))
                        .rounded(px(tokens::RADIUS_PILL))
                        .bg(category_color(category, cx));
                    part.style().flex_grow = Some(self.counts.of(category) as f32);
                    part
                }),
        )
    }
}

/// Names the categories of what was refused, each beside its colour and
/// with its count.
#[derive(IntoElement)]
pub struct Legend {
    counts: Counts,
}

impl Legend {
    pub fn new(counts: Counts) -> Self {
        Self { counts }
    }
}

impl RenderOnce for Legend {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(tokens::SPACE_4))
            .gap_y(px(tokens::SPACE_1))
            .text_size(px(tokens::TEXT_SM))
            .children(
                Category::ALL
                    .into_iter()
                    .filter(|category| self.counts.of(*category) > 0)
                    .map(|category| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(8.))
                                    .rounded(px(tokens::RADIUS_PILL))
                                    .bg(category_color(category, cx)),
                            )
                            .child(div().text_color(colors.ink_2).child(category.label()))
                            .child(
                                div()
                                    .text_color(colors.ink)
                                    .child(grouped(self.counts.of(category))),
                            )
                    }),
            )
    }
}

/// The count of each of the last days, a column for each, the categories
/// one on another.
#[derive(IntoElement)]
pub struct Days {
    /// The days, the oldest first, each with its date.
    days: Vec<(SharedString, Counts)>,
}

impl Days {
    pub fn new(days: Vec<(SharedString, Counts)>) -> Self {
        Self { days }
    }
}

impl RenderOnce for Days {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let most = self
            .days
            .iter()
            .map(|(_, counts)| counts.total())
            .max()
            .unwrap_or(0);
        let top = ceiling(most.max(1));
        let height_of = |count: u64| {
            if count == 0 {
                0.
            } else {
                // What was refused at all is seen at all.
                (count as f32 / top as f32 * PLOT_HEIGHT).max(GAP)
            }
        };
        let label = |text: String| {
            div()
                .text_size(px(tokens::TEXT_2XS))
                .line_height(px(14.))
                .text_color(colors.ink_3)
                .child(text)
        };
        // The marks on the axis: the top, its half and nothing.
        let marks = [(top, 0.), (top / 2, PLOT_HEIGHT / 2.), (0, PLOT_HEIGHT)];
        let axis = div()
            .relative()
            .flex_none()
            .w(px(AXIS_WIDTH))
            .h(px(PLOT_HEIGHT))
            .children(marks.map(|(value, y)| {
                div()
                    .absolute()
                    .top(px(y - 7.))
                    .right(px(tokens::SPACE_2))
                    .child(label(compact(value)))
            }));
        let lines = marks.map(|(value, y)| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(y))
                .h(px(1.))
                // The line the columns stand on is the firmer one.
                .bg(if value == 0 {
                    colors.line
                } else {
                    colors.line_soft
                })
        });
        let columns = self.days.iter().enumerate().map(|(place, (date, counts))| {
            let stacked: Vec<Category> = Category::ALL
                .into_iter()
                .filter(|category| counts.of(*category) > 0)
                .collect();
            let said = SharedString::from(format!("{date}: {}", in_words(*counts)));
            div()
                .id(("day", place))
                .flex()
                .flex_col()
                .flex_1()
                .justify_end()
                .items_center()
                .h_full()
                .gap(px(GAP))
                .rounded_t(px(END))
                .hover(|band| band.bg(colors.hover))
                .tooltip(move |_, cx| Tooltip::build(said.clone(), None, cx))
                // The last category is the one on top: its end is the column's.
                .children(
                    stacked
                        .iter()
                        .rev()
                        .enumerate()
                        .map(|(from_top, category)| {
                            div()
                                .flex_none()
                                .w(px(COLUMN_WIDTH))
                                .h(px(height_of(counts.of(*category))))
                                .when(from_top == 0, |segment| segment.rounded_t(px(END)))
                                .bg(category_color(*category, cx))
                        }),
                )
        });
        let ends = [self.days.first(), self.days.last()]
            .map(|day| label(day.map_or_else(String::new, |(date, _)| date.to_string())));
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_1))
            // Room for the top mark, which stands half above the plot.
            .pt(px(7.))
            .child(
                div().flex().child(axis).child(
                    div()
                        .relative()
                        .flex_1()
                        .h(px(PLOT_HEIGHT))
                        .children(lines)
                        .child(div().absolute().inset_0().flex().children(columns)),
                ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pl(px(AXIS_WIDTH))
                    .children(ends),
            )
    }
}

/// Who was refused most: a bar for each, the longest first.
#[derive(IntoElement)]
pub struct Hosts {
    hosts: Vec<(SharedString, u64)>,
    /// Each host's bar is under its name, not beside it.
    stacked: bool,
}

impl Hosts {
    pub fn new(hosts: Vec<(SharedString, u64)>) -> Self {
        Self {
            hosts,
            stacked: false,
        }
    }

    /// For a narrow card: a host's name has the whole line, its count at
    /// the end, and its bar is a thinner one under them. Beside each other
    /// they would leave a name half the card, and cut most names short.
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }
}

impl RenderOnce for Hosts {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let most = self
            .hosts
            .iter()
            .map(|(_, count)| *count)
            .max()
            .unwrap_or(1);
        if self.stacked {
            return div()
                .flex()
                .flex_col()
                .gap(px(tokens::SPACE_2))
                .text_size(px(tokens::TEXT_SM))
                .children(self.hosts.into_iter().map(|(host, count)| {
                    let share = count as f32 / most.max(1) as f32;
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(GAP + GAP))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(tokens::SPACE_3))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(colors.ink)
                                        .child(host),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(colors.ink_2)
                                        .child(grouped(count)),
                                ),
                        )
                        .child(
                            div()
                                .w(relative(share))
                                .min_w(px(GAP))
                                .h(px(BAR / 2.))
                                .rounded_r(px(END / 2.))
                                .bg(colors.ink_3),
                        )
                }));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_size(px(tokens::TEXT_SM))
            .children(self.hosts.into_iter().map(|(host, count)| {
                // The longest bar leaves room for its count after it.
                let share = count as f32 / most.max(1) as f32 * 0.86;
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .child(
                        div()
                            .flex_none()
                            .w(px(HOST_WIDTH))
                            .max_w(relative(0.5))
                            .truncate()
                            .text_color(colors.ink)
                            .child(host),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(tokens::SPACE_2))
                            .child(
                                div()
                                    .flex_none()
                                    .w(relative(share))
                                    .min_w(px(GAP))
                                    .h(px(BAR))
                                    .rounded_r(px(END))
                                    // A host is of no one category: its
                                    // bar takes no category's colour.
                                    .bg(colors.ink_3),
                            )
                            .child(div().text_color(colors.ink_2).child(grouped(count))),
                    )
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_are_set_apart() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(12_480), "12,480");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn an_axis_says_large_counts_shortly() {
        assert_eq!(compact(0), "0");
        assert_eq!(compact(9_999), "9,999");
        assert_eq!(compact(10_000), "10K");
        assert_eq!(compact(12_500), "12.5K");
        assert_eq!(compact(400_000), "400K");
        assert_eq!(compact(1_500_000), "1.5M");
    }

    #[test]
    fn an_axis_ends_at_a_round_number_whose_half_is_round() {
        assert_eq!(ceiling(1), 2);
        assert_eq!(ceiling(2), 2);
        assert_eq!(ceiling(7), 8);
        assert_eq!(ceiling(11), 20);
        assert_eq!(ceiling(133), 200);
        assert_eq!(ceiling(4_100), 6_000);
    }
}
