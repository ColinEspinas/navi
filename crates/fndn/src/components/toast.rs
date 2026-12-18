//! toast — a raised card that tells of something that happened, with one
//! thing to do about it.
//!
//! The recipe's toast: the floating surface at the card's radius with the
//! overlay shadow, the text, an action button after it (sm, which presses
//! and dismisses), and the close button (ghost, xs, square, muted). The
//! toast does not keep whether it shows, nor place itself: its caller puts
//! it in its corner and says how far it has come in ([`Toast::arrival`]
//! gives where it is drawn then). It arrives over `duration.slow` and
//! leaves over `duration.base`, both `out-strong` ([`Toast::timing`]);
//! under reduced motion it fades in place.

use crate::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, Shape, elevation,
    motion::Timing, tokens,
};
use gpui::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, SharedString, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use std::{rc::Rc, sync::Arc};

/// The widest a toast is.
const WIDTH: f32 = 356.;

type Pressed = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    text: SharedString,
    action: Option<(SharedString, Pressed)>,
    on_close: Option<Pressed>,
}

impl Toast {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            action: None,
            on_close: None,
        }
    }

    /// A button after the text, `label`, which runs `pressed`. The caller
    /// dismisses the toast then.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        pressed: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(pressed)));
        self
    }

    /// The close button, which runs `close`.
    pub fn on_close(
        mut self,
        close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(close));
        self
    }

    /// How a toast comes, when `showing`, or goes.
    pub fn timing(showing: bool) -> Timing {
        if showing {
            Timing::SLOW
        } else {
            Timing::BASE_OUT
        }
    }

    /// How far from its place, toward the edge it comes from, a toast
    /// `shown` of the way in is drawn: it travels in from that edge and
    /// goes back to it. Nothing under reduced motion.
    pub fn arrival(shown: f32, cx: &App) -> f32 {
        if cx.theme().reduced_motion() {
            0.
        } else {
            tokens::MOTION_ENTER_SHIFT * 2. * (1. - shown.clamp(0., 1.))
        }
    }
}

impl RenderOnce for Toast {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        div()
            .id(self.id.clone())
            .occlude()
            .flex()
            .items_start()
            .gap(px(10.))
            .w(px(WIDTH))
            .max_w_full()
            .p(px(tokens::SPACE_3))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .elevated_around(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().overlay),
            )
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(20.))
            .text_color(colors.ink)
            .font_family(cx.theme().font_family())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(self.text),
            )
            .when_some(self.action, |toast, (label, pressed)| {
                // A 28px button on the 20px line of the text.
                toast.child(
                    div().flex_none().my(px(-4.)).child(
                        Button::new(part("action"))
                            .label(label)
                            .size(ButtonSize::Sm)
                            .on_click(move |event, window, cx| pressed(event, window, cx)),
                    ),
                )
            })
            .when_some(self.on_close, |toast, close| {
                toast.child(
                    div().flex_none().my(px(-2.)).mr(px(-4.)).child(
                        Button::new(part("close"))
                            .icon(IconName::X)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .shape(Shape::Rounded)
                            .muted()
                            .tooltip("Dismiss", None::<SharedString>)
                            .on_click(move |event, window, cx| close(event, window, cx)),
                    ),
                )
            })
    }
}
