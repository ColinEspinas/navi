//! fndn's dialog: a window in the middle of the dimmed application, with a
//! title, a few words under it, a body and the actions in its footer.
//!
//! The caller keeps whether it is open and draws it either way: closed, it
//! draws nothing once it has faded. It comes slowly enough to be seen
//! arriving and leaves faster, under the keyboard as under the pointer.
//! While it is open it holds the keyboard, and gives it back to whatever had
//! it: the keys go to what the caller names as the first to have them, a
//! field of its body, or to the window itself. No key reaches what is under
//! it. Escape dismisses it, and so do its close button and, unless it is
//! told otherwise, a press outside it. Enter submits it, as a form is
//! submitted: what that does is the caller's; on a button, Enter presses
//! that button instead. Tab and Shift+Tab go through its controls, around
//! its ends, and never out of it.
//!
//! The actions are Buttons the caller makes: their placement alone is the
//! dialog's.

use crate::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, Shape, elevation,
    motion::{self, Timing, faded},
    tokens,
};
use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, RenderOnce, SharedString, Styled as _, Window,
    anchored, deferred, div, point, prelude::FluentBuilder as _, px, relative,
};
use std::{rc::Rc, sync::Arc};

/// Over the popups of the page under it.
const PRIORITY: usize = 2;
/// How far the close button reaches into the corner: up, down and to the
/// end, past the padding of the header.
const CLOSE_REACH_Y: f32 = 4.;
const CLOSE_REACH_END: f32 = 6.;

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// How wide the window is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogSize {
    /// 360px.
    Sm,
    /// 440px.
    #[default]
    Md,
    /// 880px, for a large preview.
    Lg,
}

impl DialogSize {
    fn width(self) -> f32 {
        match self {
            DialogSize::Sm => 360.,
            DialogSize::Md => 440.,
            DialogSize::Lg => 880.,
        }
    }
}

#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    open: bool,
    title: SharedString,
    description: Option<SharedString>,
    size: DialogSize,
    closable: bool,
    dismissed_outside: bool,
    first_focus: Option<FocusHandle>,
    body: Vec<AnyElement>,
    footer: Vec<AnyElement>,
    on_dismiss: Option<Handler>,
    on_submit: Option<Handler>,
}

/// What the dialog keeps from one frame to the next.
struct Held {
    focus: FocusHandle,
    was_open: bool,
    /// What had the keyboard when the dialog opened.
    before: Option<FocusHandle>,
}

impl Dialog {
    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self {
            id: id.into(),
            open,
            title: SharedString::default(),
            description: None,
            size: DialogSize::default(),
            closable: true,
            dismissed_outside: true,
            first_focus: None,
            body: Vec::new(),
            footer: Vec::new(),
            on_dismiss: None,
            on_submit: None,
        }
    }

    /// Names the dialog: what it is for, in a few words.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn size(mut self, size: DialogSize) -> Self {
        self.size = size;
        self
    }

    /// Whether the header has the button that closes the dialog. It has
    /// one unless told otherwise.
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    /// Whether a press outside the window dismisses it. It does unless told
    /// otherwise.
    pub fn dismissed_outside(mut self, dismissed: bool) -> Self {
        self.dismissed_outside = dismissed;
        self
    }

    /// What has the keys when the dialog opens: a field of its body. The
    /// window has them otherwise.
    pub fn first_focus(mut self, focus: &FocusHandle) -> Self {
        self.first_focus = Some(focus.clone());
        self
    }

    /// Adds an action to the footer, after those added before: the least
    /// destructive first.
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.footer.push(button.into_any_element());
        self
    }

    /// Called when the user backs out: the close button, Escape, or a press
    /// outside the window.
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    /// Called when Enter is pressed in the dialog.
    pub fn on_submit(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_submit = Some(Rc::new(handler));
        self
    }
}

impl ParentElement for Dialog {
    /// The body, under the title and the description.
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let held = window.use_keyed_state(part("held"), cx, |_, cx| Held {
            focus: cx.focus_handle(),
            was_open: false,
            before: None,
        });

        // The keyboard goes to the dialog as it opens, and back as it closes.
        // What the caller gave it to already, before or after, it keeps:
        // the dialog gives back only what it holds.
        let focus = held.read(cx).focus.clone();
        if held.read(cx).was_open != self.open {
            let focused = window.focused(cx);
            let first = self.first_focus.clone();
            let ours = |handle: &FocusHandle| *handle == focus || Some(handle) == first.as_ref();
            let holds = focused.as_ref().is_some_and(ours);
            let give_to = held.update(cx, |held, _| {
                held.was_open = self.open;
                if self.open {
                    held.before = focused.filter(|handle| !ours(handle));
                    Some(first.clone().unwrap_or_else(|| held.focus.clone()))
                } else {
                    held.before.take().filter(|_| holds)
                }
            });
            if let Some(handle) = give_to {
                window.defer(cx, move |window, cx| window.focus(&handle, cx));
            }
        }

        let shown = motion::follow(
            part("shown"),
            if self.open { 1. } else { 0. },
            if self.open {
                Timing::SLOW
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        if shown <= 0. {
            return div().into_any_element();
        }

        let call = |handler: &Option<Handler>| {
            let handler = handler.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(handler) = &handler {
                    handler(window, cx);
                }
            }
        };
        // Closing, it answers nothing more.
        let open = self.open;
        let dismiss = call(&self.on_dismiss.filter(|_| open));
        let submit = call(&self.on_submit.filter(|_| open));

        let header = div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(tokens::SPACE_3))
            .px(px(tokens::SPACE_4))
            .pt(px(tokens::SPACE_4))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(tokens::TEXT_MD))
                    .line_height(relative(1.4))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.ink)
                    .child(self.title),
            )
            .when(self.closable, |header| {
                let dismiss = dismiss.clone();
                header.child(
                    div()
                        .flex_none()
                        .my(px(-CLOSE_REACH_Y))
                        .mr(px(-CLOSE_REACH_END))
                        .child(
                            Button::new(part("close"))
                                .icon(IconName::X)
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .muted()
                                .tooltip("Close", None::<SharedString>)
                                .on_click(move |_, window, cx| dismiss(window, cx)),
                        ),
                )
            });
        let window_part = div()
            .id(part("window"))
            .occlude()
            .flex()
            .flex_col()
            .w(px(self.size.width()))
            .max_w_full()
            .rounded(px(tokens::RADIUS_WINDOW))
            .bg(colors.surface)
            .text_color(colors.ink)
            .child(header)
            .when_some(self.description, |window_part, description| {
                window_part.child(
                    div()
                        .px(px(tokens::SPACE_4))
                        .pt(px(tokens::SPACE_1))
                        .text_size(px(tokens::TEXT_SM))
                        .line_height(relative(1.5))
                        .text_color(colors.ink_2)
                        .child(description),
                )
            })
            .when(!self.body.is_empty(), |window_part| {
                window_part.child(
                    div()
                        .flex()
                        .flex_col()
                        .px(px(tokens::SPACE_4))
                        .pt(px(tokens::SPACE_3))
                        .text_size(px(tokens::TEXT_SM))
                        .line_height(relative(1.5))
                        .children(self.body),
                )
            })
            .when(!self.footer.is_empty(), |window_part| {
                window_part.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_end()
                        .gap(px(tokens::SPACE_2))
                        .p(px(tokens::SPACE_4))
                        .children(self.footer),
                )
            })
            .elevated_around(
                px(tokens::RADIUS_WINDOW),
                elevation(cx.theme().shadows().overlay),
            );

        let viewport = window.viewport_size();
        let dismissed_outside = self.dismissed_outside;
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id(part("backdrop"))
                    .track_focus(&focus)
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(viewport.width)
                    .h(viewport.height)
                    .p(px(tokens::SPACE_4))
                    .bg(faded(colors.scrim, shown))
                    .font_family(cx.theme().font_family())
                    .on_key_down({
                        let dismiss = dismiss.clone();
                        let focus = focus.clone();
                        move |event: &KeyDownEvent, window, cx| {
                            // Tab goes through the dialog's controls alone.
                            if let Some(forward) = crate::focus::tabbed(event) {
                                crate::focus::cycle(&focus, forward, window, cx);
                                cx.stop_propagation();
                                return;
                            }
                            match event.keystroke.key.as_str() {
                                "escape" => dismiss(window, cx),
                                "enter" => submit(window, cx),
                                _ => {}
                            }
                            // No key reaches what is under the dialog, but
                            // one that types in a field of the dialog: the
                            // system makes the text of a key only when the
                            // window lets it through.
                            if !types_text(event, window) {
                                cx.stop_propagation();
                            }
                        }
                    })
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        if dismissed_outside {
                            dismiss(window, cx);
                        }
                    })
                    .child(
                        div()
                            .opacity(shown)
                            // A press in the window is not one outside it.
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(window_part),
                    ),
            ),
        )
        .with_priority(PRIORITY)
        .into_any_element()
    }
}

/// Whether `event` types text in a text field of the window: a key with a
/// character, pressed with no modifier but Shift, or with Ctrl and Alt
/// together, as Windows reports AltGr (`@` on a French keyboard).
fn types_text(event: &KeyDownEvent, window: &Window) -> bool {
    let keystroke = &event.keystroke;
    let modifiers = keystroke.modifiers;
    let typing = !modifiers.platform && !modifiers.function && modifiers.control == modifiers.alt;
    typing && keystroke.key_char.is_some() && crate::editing_text(window)
}
