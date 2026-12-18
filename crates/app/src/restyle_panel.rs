//! The restyle panel: how the site of the page in view looks, changed
//! without code. It floats over the page's corner, as the find bar does,
//! and shows the restyle it is given: the parts hidden, the colours, the
//! font. Each change is an [`Ask`]: the shell makes it, keeps the restyle
//! as a mod (see [`browser_core::restyle`]), and draws the panel again.

use crate::{
    page_area,
    tab_face::{TOOL, tool},
};
use browser_core::restyle::{Colors, Font, Restyle, SIZES};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, Kbd, KbdVariant,
    SegmentedControl, Shape, Switch, SwitchSize, elevation, tokens,
};
use gpui::{
    App, Bounds, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    hsla, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

/// Wide enough for four segments of a choice, and no wider: it covers the
/// page's corner.
pub const WIDTH: f32 = 300.;
/// The radius of its corners, as a card's.
pub const RADIUS: f32 = page_area::RADIUS;
/// The width of a segment of its choices.
const SEGMENT: f32 = 64.;
/// The hues the page can be tinted with, in degrees.
const HUES: [u16; 8] = [0, 28, 50, 140, 185, 215, 260, 320];
/// The side of a swatch of a hue.
const SWATCH: f32 = 20.;
/// The most parts hidden the panel lists: the latest.
const LISTED: usize = 6;

/// What the user asks of the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Pick a part of the page to hide.
    Pick,
    StopPicking,
    /// Show the part hidden at this place of the list again.
    Unhide(usize),
    Colors(Colors),
    Tint(Option<u16>),
    Font(Font),
    /// The size one step larger, or smaller.
    Size {
        larger: bool,
    },
    /// Open the stylesheet, to write CSS of one's own in it.
    EditCss,
    /// Make a file of the mod, to send to someone.
    Share,
    /// Turn the restyle on or off.
    TurnOn(bool),
    /// Take the restyle away.
    Delete,
    Close,
}

pub type AskHandler = Rc<dyn Fn(Ask, &mut Window, &mut App)>;
/// Told where the panel is each time it is drawn.
pub type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct RestylePanel {
    site: SharedString,
    restyle: Restyle,
    /// The restyle is a mod that is on.
    on: bool,
    /// Its mod is there: there is something to turn off, share or delete.
    kept: bool,
    picking: bool,
    /// What was just done, or what is wrong (`true`), said under the header.
    note: Option<(SharedString, bool)>,
    on_ask: AskHandler,
    on_bounds: BoundsHandler,
}

impl RestylePanel {
    pub fn new(
        site: impl Into<SharedString>,
        restyle: Restyle,
        on_ask: AskHandler,
        on_bounds: BoundsHandler,
    ) -> Self {
        Self {
            site: site.into(),
            restyle,
            on: false,
            kept: false,
            picking: false,
            note: None,
            on_ask,
            on_bounds,
        }
    }

    pub fn kept(mut self, kept: bool, on: bool) -> Self {
        self.kept = kept;
        self.on = on;
        self
    }

    pub fn picking(mut self, picking: bool) -> Self {
        self.picking = picking;
        self
    }

    pub fn note(mut self, note: Option<(String, bool)>) -> Self {
        self.note = note.map(|(text, problem)| (text.into(), problem));
        self
    }
}

/// The name of a group of the panel's controls.
fn heading(text: &'static str, cx: &App) -> impl IntoElement {
    div()
        .text_size(px(tokens::TEXT_XS))
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().colors().ink_2)
        .child(text)
}

impl RenderOnce for RestylePanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let Self {
            site,
            restyle,
            on,
            kept,
            picking,
            note,
            on_ask,
            on_bounds,
        } = self;
        let ask = |ask: Ask| {
            let on_ask = on_ask.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                on_ask(ask.clone(), window, cx)
            }
        };

        let header = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .py(px(6.))
            .pl(px(tokens::SPACE_3))
            .pr(px(6.))
            .border_b_1()
            .border_color(colors.line)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink)
                            .child("Restyle"),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_2)
                            .child(site),
                    ),
            )
            .when(kept, |header| {
                let on_ask = on_ask.clone();
                header.child(
                    Switch::new("restyle-on", on)
                        .size(SwitchSize::Sm)
                        .on_change(move |on, window, cx| on_ask(Ask::TurnOn(on), window, cx)),
                )
            })
            .child(
                tool("restyle-close", IconName::X)
                    .tooltip("Close", Some(SharedString::from("Esc")))
                    .on_click(ask(Ask::Close)),
            );

        // Hiding parts: the button that picks, what to do while picking,
        // and the parts hidden, the latest first.
        let hidden_count = restyle.hidden.len();
        let listed: Vec<(usize, SharedString)> = restyle
            .hidden
            .iter()
            .enumerate()
            .rev()
            .take(LISTED)
            .map(|(at, hidden)| (at, SharedString::from(hidden.label.clone())))
            .collect();
        let hide = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .p(px(tokens::SPACE_3))
            .border_b_1()
            .border_color(colors.line_soft)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(
                        Button::new("restyle-pick")
                            .icon(IconName::CursorClick)
                            .label(if picking { "Done" } else { "Hide parts" })
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .when(picking, |button| button.variant(ButtonVariant::Secondary))
                            .on_click(ask(if picking { Ask::StopPicking } else { Ask::Pick })),
                    )
                    .when(picking, |row| {
                        row.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(tokens::TEXT_XS))
                                .text_color(colors.ink_2)
                                .child("Click a part to hide it")
                                .child(Kbd::new("Esc").variant(KbdVariant::Plain)),
                        )
                    }),
            )
            .children(listed.into_iter().map(|(at, label)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .h(px(TOOL))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(tokens::TEXT_SM))
                            .text_color(colors.ink)
                            .child(label),
                    )
                    .child(
                        tool(("restyle-unhide", at), IconName::ArrowCounterClockwise)
                            .tooltip("Show again", None::<SharedString>)
                            .on_click(ask(Ask::Unhide(at))),
                    )
            }))
            .when(hidden_count > LISTED, |list| {
                list.child(
                    div()
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_2)
                        .child(format!("{} more hidden", hidden_count - LISTED)),
                )
            });

        // Colours: a choice, and the hues to tint with.
        let chosen_colors = Colors::ALL
            .iter()
            .position(|colors| *colors == restyle.colors)
            .unwrap_or(0);
        let colors_choice = Colors::ALL.iter().fold(
            SegmentedControl::new("restyle-colors", chosen_colors).segment_width(px(SEGMENT)),
            |control, colors| control.option(colors.label()),
        );
        let swatch = |id: usize, hue: Option<u16>| {
            let chosen = restyle.tint == hue;
            let on_ask = on_ask.clone();
            div()
                .id(("restyle-tint", id))
                .flex()
                .items_center()
                .justify_center()
                .size(px(SWATCH))
                .rounded_full()
                .cursor_pointer()
                .border_2()
                .border_color(if chosen { colors.ink } else { colors.line })
                .map(|swatch| match hue {
                    Some(hue) => swatch.bg(hsla(f32::from(hue) / 360., 0.75, 0.55, 1.)),
                    None => swatch.bg(colors.surface).child(
                        fndn::Icon::new(IconName::X)
                            .size(px(10.))
                            .color(colors.ink_3),
                    ),
                })
                .on_click(move |_, window, cx| on_ask(Ask::Tint(hue), window, cx))
        };
        let colours = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .p(px(tokens::SPACE_3))
            .border_b_1()
            .border_color(colors.line_soft)
            .child(heading("Colours", cx))
            .child({
                let on_ask = on_ask.clone();
                colors_choice.on_change(move |at, window, cx| {
                    on_ask(Ask::Colors(Colors::ALL[at]), window, cx)
                })
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(swatch(0, None))
                    .children(
                        HUES.iter()
                            .enumerate()
                            .map(|(at, hue)| swatch(at + 1, Some(*hue))),
                    ),
            );

        // The font, and the size.
        let chosen_font = Font::ALL
            .iter()
            .position(|font| *font == restyle.font)
            .unwrap_or(0);
        let font_choice = Font::ALL.iter().fold(
            SegmentedControl::new("restyle-font", chosen_font).segment_width(px(SEGMENT)),
            |control, font| control.option(font.label()),
        );
        let font = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .p(px(tokens::SPACE_3))
            .child(heading("Font", cx))
            .child({
                let on_ask = on_ask.clone();
                font_choice
                    .on_change(move |at, window, cx| on_ask(Ask::Font(Font::ALL[at]), window, cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .text_color(colors.ink)
                            .child("Size"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(
                                tool("restyle-smaller", IconName::Minus)
                                    .disabled(restyle.size <= *SIZES.start())
                                    .tooltip("Smaller", None::<SharedString>)
                                    .on_click(ask(Ask::Size { larger: false })),
                            )
                            .child(
                                div()
                                    .w(px(44.))
                                    .text_center()
                                    .text_size(px(tokens::TEXT_SM))
                                    .text_color(colors.ink)
                                    .child(format!("{}%", restyle.size)),
                            )
                            .child(
                                tool("restyle-larger", IconName::Plus)
                                    .disabled(restyle.size >= *SIZES.end())
                                    .tooltip("Larger", None::<SharedString>)
                                    .on_click(ask(Ask::Size { larger: true })),
                            ),
                    ),
            );

        // What is done with the restyle as a whole.
        let footer = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .p(px(10.))
            .border_t_1()
            .border_color(colors.line)
            .rounded_b(px(RADIUS))
            .bg(colors.inset)
            .child(
                Button::new("restyle-css")
                    .icon(IconName::Code)
                    .label("Edit CSS")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(ask(Ask::EditCss)),
            )
            .child(
                Button::new("restyle-share")
                    .icon(IconName::ShareNetwork)
                    .label("Share")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .disabled(!kept)
                    .on_click(ask(Ask::Share)),
            )
            .child(div().flex_1())
            .child(
                tool("restyle-delete", IconName::Trash)
                    .disabled(!kept)
                    .tooltip("Delete restyle", None::<SharedString>)
                    .on_click(ask(Ask::Delete)),
            );

        div()
            .id("restyle-panel")
            .relative()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .elevated(px(RADIUS), elevation(shadows.raised))
            .text_size(px(tokens::TEXT_SM))
            .on_key_down({
                let on_ask = on_ask.clone();
                move |event, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        let ask = if picking {
                            Ask::StopPicking
                        } else {
                            Ask::Close
                        };
                        on_ask(ask, window, cx);
                    }
                }
            })
            // Where the panel is: the page leaves the pointer to it there.
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(header)
            .when_some(note, |panel, (note, problem)| {
                panel.child(
                    div()
                        .px(px(tokens::SPACE_3))
                        .py(px(tokens::SPACE_2))
                        .border_b_1()
                        .border_color(colors.line_soft)
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(if problem { colors.red } else { colors.ink_2 })
                        .child(note),
                )
            })
            .child(hide)
            .child(colours)
            .child(font)
            .child(footer)
    }
}
