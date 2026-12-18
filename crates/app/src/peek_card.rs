//! The card of a peek: a page shown over the one it was opened from, which
//! stays in view, dimmed, around it.
//!
//! It follows fndn's dialog: a window on the overlay shadow, over the scrim.
//! Its head names the page and holds the two things done with a peek, in
//! the manner of a card's header; under it is the page, as any page is
//! shown in the browser, with what goes over a page.
//!
//! The engine draws the page under the shell, and the shell cannot see
//! through what it draws itself: the scrim is drawn around the card and not
//! under it, and so are the card's shadows. While the card comes and while
//! it goes, there is no page in it, and the scrim is drawn whole.

use crate::{
    navigation::{self, shortcut},
    page_area::Corner,
    shell::{Intent, IntentHandler},
    tab_face::{SITE_ICON, TOOL, TabFace, tool},
};
use browser_core::{Command, Keymap};
use fndn::{
    ActiveTheme as _, Elevated as _, Icon, IconName, Spinner, elevation, motion::faded, tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative,
};

/// The radius of the card's corners: a window's, as a dialog has.
pub const RADIUS: f32 = tokens::RADIUS_WINDOW;
/// The head holds buttons of the working size, 4px in from its edges, as
/// the browser's other bars do.
const HEAD: f32 = TOOL + 2. * INSET;
const INSET: f32 = 4.;
/// How far the card stands from the top and the bottom of the page under
/// it.
const ABOVE: f32 = tokens::SPACE_6;
/// How much of that page's width is left on each side of the card: enough
/// of the page stays in view to say what the peek was opened from.
const BESIDE: f32 = 0.08;
/// The least left on each side, however narrow the page.
const BESIDE_LEAST: f32 = tokens::SPACE_6;
/// The most of the head the site's name takes from the title.
const SITE_MOST: f32 = 0.4;
/// The side of the glyphs of the summary's band.
const SUMMARY_GLYPH: f32 = 14.;

/// What the card shows.
pub struct Peeked {
    /// The page's icon and title, as its tab would have them.
    pub face: TabFace,
    /// Whose page it is.
    pub site: SharedString,
    /// The page, and what goes over it: a page area set within the card.
    pub body: AnyElement,
    /// The page took the whole screen: nothing of the card is around it.
    pub whole: bool,
    /// What Claude said of the page, at the top of the card, once asked.
    pub summary: Option<PeekSummary>,
    /// The head has the button that asks for a summary: the user turned
    /// summaries on, and the page is not private.
    pub summarize: bool,
}

/// What Claude says of the page of a peek, asked with the head's button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeekSummary {
    /// The question is out.
    Asking,
    /// Three points at most.
    Points(Vec<SharedString>),
    /// Why there is none.
    Failed(SharedString),
}

/// The band under the head that holds what Claude said of the page: its
/// points, a line while it is asked, or why there is none. The page under
/// it gives it its room.
fn summary_band(summary: PeekSummary, cx: &App) -> gpui::Div {
    let colors = cx.theme().colors();
    let said =
        match summary {
            PeekSummary::Asking => div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .text_color(colors.ink_2)
                .child(Spinner::new("peek-summary-asking").size(px(SUMMARY_GLYPH)))
                .child("Summarizing…"),
            PeekSummary::Points(points) => div()
                .flex()
                .flex_col()
                .gap(px(tokens::SPACE_1))
                .children(points.into_iter().map(|point| {
                    div()
                        .flex()
                        .gap(px(tokens::SPACE_2))
                        .child(div().flex_none().text_color(colors.ink_3).child("•"))
                        .child(div().flex_1().min_w_0().child(point))
                })),
            PeekSummary::Failed(why) => div().text_color(colors.ink_2).child(why),
        };
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(tokens::SPACE_3))
        .px(px(tokens::SPACE_4))
        .py(px(tokens::SPACE_3))
        .bg(colors.surface)
        .border_b_1()
        .border_color(colors.line)
        .text_size(px(tokens::TEXT_SM))
        .text_color(colors.ink)
        .child(
            div()
                .flex_none()
                .mt(px(2.))
                .text_color(colors.ink_3)
                .child(Icon::new(IconName::Sparkle).size(px(SUMMARY_GLYPH))),
        )
        .child(div().flex_1().min_w_0().child(said))
}

/// What lies over the page of a tab that has a peek: that page dimmed, and
/// the card. It fills the element it is a child of, which is the area of
/// the page under it.
#[derive(IntoElement)]
pub struct PeekCard {
    peeked: Option<Peeked>,
    shown: f32,
    rounded: bool,
    keep: Option<SharedString>,
    close: Option<SharedString>,
    on_intent: IntentHandler,
}

impl PeekCard {
    /// The card of `peeked`, or with `None` what is left of it once the
    /// peek is gone: the page under it comes out of the dimming. `shown`
    /// goes from 0, not there, to 1, there.
    pub fn new(
        peeked: Option<Peeked>,
        shown: f32,
        keymap: &Keymap,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            peeked,
            shown,
            rounded: true,
            keep: shortcut(keymap, Command::KeepPeek),
            close: shortcut(keymap, Command::ClosePeek),
            on_intent,
        }
    }

    /// Whether the page under the card has rounded corners: the dimming
    /// has the shape of what it dims.
    pub fn rounded(mut self, rounded: bool) -> Self {
        self.rounded = rounded;
        self
    }
}

impl RenderOnce for PeekCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let scrim = faded(colors.scrim, self.shown);
        let layer = div().absolute().inset_0().overflow_hidden();
        // The page under the card has the corners of a card.
        let corners = if self.rounded {
            tokens::RADIUS_CARD
        } else {
            0.
        };
        let whole_scrim = || div().absolute().inset_0().rounded(px(corners)).bg(scrim);
        let Some(peeked) = self.peeked else {
            // The peek is gone, and the page under it has the pointer again.
            return layer.child(whole_scrim());
        };
        if peeked.whole {
            return layer.child(div().flex().size_full().child(peeked.body));
        }

        // In its place, the card has its page in it: the scrim goes around.
        let settled = self.shown >= 1.;
        // It grows into its place from fndn's popup scale as it comes,
        // and back as it goes, about its middle as a dialog does. GPUI
        // cannot scale what it draws: the card is set in from each side of
        // its place by the share of it it would be short of. Reduced motion
        // keeps the fade and drops the growth.
        let inset = if cx.theme().reduced_motion() {
            0.
        } else {
            (1. - tokens::MOTION_POPUP_SCALE) / 2. * (1. - self.shown.clamp(0., 1.))
        };
        let run = |command: Command| {
            let on_intent = self.on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(command), window, cx)
            }
        };
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(HEAD))
            .pl(px(tokens::SPACE_3))
            .pr(px(INSET))
            .rounded_t(px(RADIUS))
            .bg(colors.surface)
            .border_b_1()
            .border_color(colors.line)
            .child(
                div()
                    .flex_none()
                    .size(px(SITE_ICON))
                    .child(peeked.face.icon(SITE_ICON, window, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .child(peeked.face.title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .max_w(relative(SITE_MOST))
                    .truncate()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_2)
                    .child(peeked.site),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(navigation::GAP))
                    // Asked once, the summary is there: the button is for
                    // asking again only when it failed.
                    .when(
                        peeked.summarize
                            && matches!(peeked.summary, None | Some(PeekSummary::Failed(_))),
                        |tools| {
                            tools.child(
                                tool("peek-summarize", IconName::Sparkle)
                                    .tooltip("Summarize", None::<SharedString>)
                                    .on_click(run(Command::SummarizePeek)),
                            )
                        },
                    )
                    .child(
                        tool("peek-keep", IconName::ArrowsOutSimple)
                            .tooltip(Command::KeepPeek.label(), self.keep)
                            .on_click(run(Command::KeepPeek)),
                    )
                    .child(
                        tool("peek-close", IconName::X)
                            .tooltip(Command::ClosePeek.label(), self.close)
                            .on_click(run(Command::ClosePeek)),
                    ),
            );
        let card = div()
            .absolute()
            .top(relative(inset))
            .bottom(relative(inset))
            .left(relative(inset))
            .right(relative(inset))
            .flex()
            .flex_col()
            .opacity(self.shown)
            // Coming or going, the card has no page in it: it is filled as
            // a page that has drawn nothing yet is, from the first frame.
            .when(!settled, |card| card.rounded(px(RADIUS)).bg(colors.page))
            // A press in the card is not one beside it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The card is see-through where its page is: what is dimmed
            // around its corners is drawn there, and nowhere under it. It
            // is drawn first: the card's edge runs over it.
            .when(settled, |card| {
                card.children(Corner::ALL.map(|corner| corner.cover(RADIUS, scrim.into())))
            })
            .child(head)
            .children(peeked.summary.map(|summary| summary_band(summary, cx)))
            .child(div().flex().flex_1().min_h_0().child(peeked.body))
            // Over the head: its fill stops at the ring.
            .elevated_around(px(RADIUS), elevation(cx.theme().shadows().overlay));

        // The card in its place over the page, or with `None` the scrim
        // around that place: the two are laid out alike, so that one fits
        // the other, and the scrim is drawn whole before the card, whose
        // edge and shadows lie over it.
        let framed = |card: Option<gpui::Div>| {
            let filled = card.is_none();
            let band = || div().flex_none().when(filled, |band| band.bg(scrim));
            let above = || band().w_full().h(px(ABOVE));
            let beside = || band().w(relative(BESIDE)).min_w(px(BESIDE_LEAST)).h_full();
            let place = div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full();
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .child(above().rounded_t(px(corners)))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .child(beside())
                        .child(match card {
                            Some(card) => place.child(card),
                            None => place,
                        })
                        .child(beside()),
                )
                .child(above().rounded_b(px(corners)))
        };
        let dismiss = self.on_intent.clone();
        layer
            // Nothing under the card is under the pointer, and a press
            // beside the card closes the peek.
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                dismiss(Intent::Run(Command::ClosePeek), window, cx)
            })
            .child(if settled { framed(None) } else { whole_scrim() })
            .child(framed(Some(card)))
    }
}
