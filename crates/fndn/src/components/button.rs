//! button — the system's core button.
//!
//! Heights follow the one scale every control shares: xs 24, sm 28, md 32,
//! lg 36. A button with an icon and no label is square.
//!
//! fndn has a pressed button scale down a little. GPUI cannot scale what it
//! draws, so a press here darkens instead, as fndn's rows do: a ghost or
//! outline button takes the pressed fill, and a filled one goes a step past
//! the colour of its hover, the way its hover went. Either way the press is
//! never the colour of the hover, which would hide it.

use crate::{
    ActiveTheme as _, Elevated as _, Glyph, Icon, IconName, ProgressRing, Tooltip, css_shadow,
    elevation, focus,
    motion::{self, faded, mix},
    tokens,
};
use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, ElementId, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, RenderOnce, Rgba,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

const CLEAR: Rgba = Rgba {
    r: 0.,
    g: 0.,
    b: 0.,
    a: 0.,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// The surface with a hairline ring.
    #[default]
    Outline,
    /// Filled with ink: the one main action of a view.
    Primary,
    Secondary,
    Accent,
    /// Transparent until hovered, for toolbars.
    Ghost,
    /// Filled red: the button that destroys, where the decision is made (the
    /// action of an alert dialog).
    Danger,
    /// The button of a danger zone: red text and a red edge on the surface.
    /// Hovered it fills red, so the risk shows before the press.
    DangerOutline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
}

impl ButtonSize {
    fn height(self) -> f32 {
        match self {
            ButtonSize::Xs => 24.,
            ButtonSize::Sm => 28.,
            ButtonSize::Md => 32.,
            ButtonSize::Lg => 36.,
        }
    }

    fn text(self) -> f32 {
        match self {
            ButtonSize::Xs => tokens::TEXT_XS,
            ButtonSize::Sm => tokens::TEXT_SM,
            ButtonSize::Md | ButtonSize::Lg => tokens::TEXT_MD,
        }
    }

    fn padding(self) -> f32 {
        match self {
            ButtonSize::Xs => 6.,
            ButtonSize::Sm => 12.,
            ButtonSize::Md => 16.,
            ButtonSize::Lg => 18.,
        }
    }

    fn gap(self) -> f32 {
        match self {
            ButtonSize::Xs => 4.,
            ButtonSize::Sm => 6.,
            ButtonSize::Md | ButtonSize::Lg => 8.,
        }
    }

    /// An icon on its own reads a size larger than one next to a label.
    fn lone_icon(self) -> f32 {
        match self {
            ButtonSize::Xs => 14.,
            ButtonSize::Sm => 15.,
            ButtonSize::Md => 16.,
            ButtonSize::Lg => 18.,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Pill,
    /// The corners of a field of the same height.
    Rounded,
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// The colour as far past `to` as `to` is from `from`: where a press takes a
/// fill that its hover took from `from` to `to`, darker in a light theme and
/// lighter in a dark one when the hover is.
fn beyond(from: Rgba, to: Rgba) -> Rgba {
    let past = |from: f32, to: f32| (2. * to - from).clamp(0., 1.);
    Rgba {
        r: past(from.r, to.r),
        g: past(from.g, to.g),
        b: past(from.b, to.b),
        a: to.a,
    }
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<Glyph>,
    icon_color: Option<Rgba>,
    picture: Option<AnyElement>,
    variant: ButtonVariant,
    size: ButtonSize,
    shape: Shape,
    muted: bool,
    pub(super) shrinks: bool,
    disabled: bool,
    focused: bool,
    tab_stop: bool,
    keys: Option<FocusHandle>,
    open: bool,
    caret: bool,
    progress: Option<f32>,
    tooltip: Option<(SharedString, Option<SharedString>)>,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            icon: None,
            icon_color: None,
            picture: None,
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            shape: Shape::default(),
            muted: false,
            shrinks: false,
            disabled: false,
            focused: false,
            tab_stop: true,
            keys: None,
            open: false,
            caret: false,
            progress: None,
            tooltip: None,
            on_click: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn icon(mut self, icon: impl Into<Glyph>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Tints the icon with a colour of its own, as an icon in a button may
    /// have: the mark of something coloured. The label keeps the button's.
    pub fn icon_color(mut self, color: Rgba) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// A picture in place of the icon, as large as an icon would be: the
    /// mark of something the system has no icon for, an extension's.
    pub fn picture(mut self, picture: impl IntoElement) -> Self {
        self.picture = Some(picture.into_any_element());
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }

    /// Quiet at rest, ink when hovered: the icon buttons of headers and toolbars.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// In a row too narrow for it, it gives up width: its label is cut
    /// short with an ellipsis, as the chips of a one-line row are.
    pub fn shrinks(mut self) -> Self {
        self.shrinks = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The keys go to this button: it wears the system's focus ring. For
    /// the keyboard only, never for a press of the pointer. A button that
    /// has the keys itself (see [`crate::focus`]) wears it without being
    /// told.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Leaves the button out of the order Tab goes through, for a button
    /// the keys reach another way, as the close button of a row the arrows
    /// go to. It is in the order unless told otherwise, while it can be
    /// pressed.
    pub fn tab_stop(mut self, stop: bool) -> Self {
        self.tab_stop = stop;
        self
    }

    /// The keys' place the button takes, when its caller keeps it: a menu
    /// gives the keys back to its button as it closes.
    pub fn keys(mut self, handle: &FocusHandle) -> Self {
        self.keys = Some(handle.clone());
        self
    }

    /// What the button opens is open: a ghost or outline button keeps the
    /// fill it has when pressed or hovered, and a muted one its ink, whether
    /// the pointer is on it or not.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Ends the label with a caret: the button opens a menu of choices,
    /// the one chosen its label.
    pub fn caret(mut self, caret: bool) -> Self {
        self.caret = caret;
        self
    }

    /// Rings the button's icon with how far something has come, from 0 to
    /// 1: the button of a task that is under way.
    pub fn progress(mut self, progress: Option<f32>) -> Self {
        self.progress = progress;
        self
    }

    /// Names the button when hovered, with the key that does the same.
    pub fn tooltip(
        mut self,
        label: impl Into<SharedString>,
        shortcut: Option<impl Into<SharedString>>,
    ) -> Self {
        self.tooltip = Some((label.into(), shortcut.map(Into::into)));
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let square = self.label.is_none();
        // Hover fades in and out: the colours below are mixed by how much
        // the pointer is on the button.
        let (hovered, on_hover) = motion::hover(
            ElementId::NamedChild(Arc::new(self.id.clone()), "hover".into()),
            window,
            cx,
        );
        let hovered = if self.disabled { 0. } else { hovered };
        let height = self.size.height();
        let radius = match self.shape {
            Shape::Pill => tokens::RADIUS_PILL,
            // A field's corners: chip up to 28px, control from 32px.
            Shape::Rounded if height <= 28. => tokens::RADIUS_CHIP,
            Shape::Rounded => tokens::RADIUS_CONTROL,
        };
        let resting_text = match (self.variant, self.muted, square) {
            (ButtonVariant::Primary, ..) => colors.on_ink,
            (ButtonVariant::Accent | ButtonVariant::Danger, ..) => colors.on_accent,
            (ButtonVariant::DangerOutline, ..) => mix(colors.red, colors.on_accent, hovered),
            (_, true, _) if self.open => colors.ink,
            (_, true, true) => colors.ink_3,
            (_, true, false) => colors.ink_2,
            _ => colors.ink,
        };
        let icon_size = if square {
            self.size.lone_icon()
        } else {
            self.size.text()
        };

        let ring = ElementId::NamedChild(Arc::new(self.id.clone()), "ring".into());
        // A button that does nothing takes no keys.
        let reachable = self.tab_stop && !self.disabled && self.on_click.is_some();
        // Keys its caller keeps are the caller's to hear.
        let kept = self.keys.is_some();
        let keys = match self.keys.take() {
            Some(keys) => keys.tab_stop(reachable),
            None => focus::handle(&self.id, reachable, window, cx),
        };
        let focused = self.focused || focus::shows(&keys, window);

        div()
            .id(self.id)
            .track_focus(&keys)
            // A press of the pointer leaves the keys where they were.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            // Enter and Space press the button as they come up; going down,
            // they reach nothing around it, as a dialog that Enter submits.
            .when(reachable && !kept, |button| {
                button.on_key_down(|event, _, cx| {
                    if focus::presses(event) {
                        cx.stop_propagation();
                    }
                })
            })
            .relative()
            .flex()
            .map(|button| {
                if self.shrinks {
                    button.flex_shrink_1().min_w_0()
                } else {
                    button.flex_none()
                }
            })
            .items_center()
            .justify_center()
            .h(px(height))
            .gap(px(self.size.gap()))
            .rounded(px(radius))
            .text_size(px(self.size.text()))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if self.muted {
                mix(resting_text, colors.ink, hovered)
            } else {
                resting_text
            })
            .map(|button| {
                if square {
                    button.w(px(height))
                } else {
                    button.px(px(self.size.padding()))
                }
            })
            .map(|button| match self.variant {
                // Open, it keeps the hover fill; hovered then, it shows the
                // hover all the same.
                ButtonVariant::Outline => button
                    .bg(mix(
                        if self.open {
                            colors.hover
                        } else {
                            colors.surface
                        },
                        colors.inset,
                        hovered,
                    ))
                    .elevated(px(radius), edge_of(elevation(shadows.btn))),
                ButtonVariant::Primary => button.bg(colors.ink).opacity(1. - 0.1 * hovered),
                ButtonVariant::Secondary => {
                    button.bg(mix(colors.hover_2, colors.line_strong, hovered))
                }
                ButtonVariant::Accent => button.bg(mix(colors.accent, colors.accent_ink, hovered)),
                // Open, it keeps the pressed fill, hovered or not.
                ButtonVariant::Ghost if self.open => button.bg(colors.hover_2),
                ButtonVariant::Ghost => button.bg(mix(CLEAR, colors.hover, hovered)),
                ButtonVariant::Danger => button.bg(colors.red).opacity(1. - 0.08 * hovered),
                ButtonVariant::DangerOutline => button
                    .bg(mix(colors.surface, colors.red, hovered))
                    .elevated(
                        px(radius),
                        vec![css_shadow(
                            faded(colors.red, 0.55 + 0.45 * hovered),
                            0.,
                            0.,
                            0.,
                            1.,
                        )],
                    ),
            })
            .when(self.disabled, |button| button.opacity(0.5))
            .when(!self.disabled, |button| {
                button
                    .cursor_pointer()
                    .on_hover(on_hover)
                    .active(move |style| match self.variant {
                        ButtonVariant::Outline | ButtonVariant::Ghost => style.bg(colors.hover_2),
                        ButtonVariant::Primary => style.opacity(0.8),
                        ButtonVariant::Secondary => {
                            style.bg(beyond(colors.hover_2, colors.line_strong))
                        }
                        ButtonVariant::Accent => style.bg(beyond(colors.accent, colors.accent_ink)),
                        ButtonVariant::Danger => style.opacity(0.84),
                        ButtonVariant::DangerOutline => style.opacity(0.92),
                    })
            })
            .when_some(self.icon, |button, icon| {
                let icon = Icon::new(icon).size(px(icon_size));
                let icon = match self.icon_color {
                    Some(color) => icon.color(color),
                    None => icon,
                };
                match self.progress {
                    Some(progress) => button.child(ProgressRing::new(ring, progress).child(icon)),
                    None => button.child(icon),
                }
            })
            .when_some(self.picture.take(), |button, picture| {
                button.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(icon_size))
                        .child(picture),
                )
            })
            .when_some(self.label, |button, label| {
                button.child(div().min_w_0().truncate().child(label))
            })
            .when(self.caret, |button| {
                button.child(
                    Icon::new(IconName::CaretDown)
                        .size(px(10.))
                        .color(colors.ink_3),
                )
            })
            // The ring follows the button's corners, and is neither faded
            // nor part of the button's shape.
            .when(focused && !self.disabled, |button| {
                button.child(focus::ring(radius, colors.accent))
            })
            // Open, what it opened says more than its tooltip, which would
            // cover it.
            .when_some(
                self.tooltip.filter(|_| !self.open),
                |button, (label, shortcut)| {
                    button.tooltip(move |_, cx| Tooltip::build(label.clone(), shortcut.clone(), cx))
                },
            )
            .when_some(
                self.on_click.filter(|_| !self.disabled),
                |button, handler| button.on_click(handler),
            )
    }
}

/// The edge of an elevation alone: its ring, without the shadow under it.
/// Navi's buttons lie flat, edged by a line; only what floats casts a
/// shadow.
pub(crate) fn edge_of(shadows: Vec<BoxShadow>) -> Vec<BoxShadow> {
    shadows
        .into_iter()
        .filter(|shadow| shadow.blur_radius == px(0.) && shadow.offset == point(px(0.), px(0.)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(lightness: f32) -> Rgba {
        Rgba {
            r: lightness,
            g: lightness,
            b: lightness,
            a: 1.,
        }
    }

    #[test]
    fn a_press_goes_past_the_hover_the_way_the_hover_went() {
        // A hover that darkens: the press is darker still.
        assert_eq!(beyond(grey(0.75), grey(0.5)), grey(0.25));
        // A hover that lightens, as in a dark theme: the press is lighter.
        assert_eq!(beyond(grey(0.5), grey(0.75)), grey(1.));
    }

    #[test]
    fn a_press_stays_a_colour() {
        assert_eq!(beyond(grey(0.5), grey(0.9)), grey(1.));
        assert_eq!(beyond(grey(0.3), grey(0.1)), grey(0.));
    }
}
