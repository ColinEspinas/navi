//! The fndn design system for GPUI.
//!
//! fndn describes itself in files that no framework owns: its tokens, its
//! icons and what each component is. This crate is the GPUI reading of them.
//! The tokens and icons are generated from the spec files in `spec/` when the
//! crate is built, so a change of the design system is a change of those files.
//!
//! Call [`init`] once when the application starts, and serve [`Assets`].

mod assets;
mod components;
mod elevated;
pub mod focus;
mod icon;
pub mod layer;
pub mod motion;
mod theme;
mod toned;

/// The design tokens, generated from `spec/tokens.json`.
pub mod tokens {
    use crate::motion::CubicBezier;
    use gpui::Rgba;
    use std::time::Duration;

    /// One layer of an elevation's shadow, in pixels.
    #[derive(Clone, Copy, Debug)]
    pub struct ShadowLayer {
        pub x: f32,
        pub y: f32,
        pub blur: f32,
        pub spread: f32,
        pub color: Rgba,
        /// The color token the layer takes its color from, as `line`, if
        /// it takes one: a palette with another color for it gives the
        /// layer that color too.
        pub token: Option<&'static str>,
    }

    include!(concat!(env!("OUT_DIR"), "/tokens.rs"));

    /// The family every text is set in, as the design system names it. A
    /// platform may know it by another name: set text in
    /// [`Theme::font_family`](crate::Theme::font_family).
    pub const FONT_SANS: &str = "Inter Variable";
}

#[cfg(test)]
#[path = "../build/oklch.rs"]
mod oklch;

pub use assets::Assets;
/// What a text field does when asked from outside it, as a menu bar asks:
/// the actions its own keys are bound to.
pub mod text_actions {
    pub use crate::components::text_field::{Copy, Cut, Paste, SelectAll};
}

pub use components::{
    alert::{Alert, AlertTone},
    alert_dialog::AlertDialog,
    button::{Button, ButtonSize, ButtonVariant, Shape},
    card::{Card, CardBody, CardFooter, CardHeader},
    checkbox::Checkbox,
    collapsible::Collapsible,
    count::{Count, CountSize, CountVariant, tabular_figures},
    dialog::{Dialog, DialogSize},
    empty_state::{EmptyState, EmptyStateAlign, EmptyStateSize},
    field::Field,
    glide_list::{GlideList, RowsCard},
    input_group::InputGroup,
    kbd::{Kbd, KbdVariant},
    menu::{Menu, MenuItem, MenuKey, MenuPanel, menu_key, step as menu_step, typed as menu_typed},
    number_input::NumberInput,
    option_row::OptionRow,
    page_header::PageHeader,
    password_input::PasswordInput,
    popover::Popover,
    progress::{Progress, ProgressSize},
    progress_line::ProgressLine,
    progress_ring::{ProgressRing, RingSize},
    scroll_area::ScrollArea,
    segmented_control::SegmentedControl,
    select::Select,
    spinner::Spinner,
    splitter::SplitterHandle,
    switch::{Switch, SwitchSize},
    table::{Column, Table},
    tabs::Tabs,
    tag::{Tag, TagSize, TagTone, TagVariant},
    text_area::{TextArea, TextAreaEvent},
    text_field::{TextEdit, TextField, TextFieldEvent, TextFieldMenu, on_text_field_menu},
    toast::Toast,
    toggle_group::{Toggle, ToggleGroup},
    tooltip::{Tooltip, tooltip_chip},
};
pub use elevated::Elevated;
pub use icon::{Glyph, Icon, IconName};
pub use theme::{ActiveTheme, Mode, Theme, css_shadow, elevation};
pub use toned::{Toned, toned};

/// Whether the keys of `window` are in a text field or a text area of the
/// design system: what edits text there (copy, paste, undo) is the
/// field's, whatever the application does with those keys elsewhere.
pub fn editing_text(window: &gpui::Window) -> bool {
    window.context_stack().iter().any(|context| {
        context.contains(components::text_field::KEY_CONTEXT)
            || context.contains(components::text_area::KEY_CONTEXT)
    })
}

/// Whether `event` types text in a text field or a text area of `window`.
///
/// A key handler that holds the keys of a part of the window, a dialog or
/// a card, must let such a key go on: the system makes the text of a key
/// only when the window does not keep the key to itself.
pub fn types_text(event: &gpui::KeyDownEvent, window: &gpui::Window) -> bool {
    makes_text(&event.keystroke) && editing_text(window)
}

/// Whether `keystroke` makes text: a key with a character, pressed with no
/// modifier but Shift, or with Ctrl and Alt together, as Windows reports
/// AltGr (`@` on a French keyboard).
fn makes_text(keystroke: &gpui::Keystroke) -> bool {
    let modifiers = keystroke.modifiers;
    let typing = !modifiers.platform && !modifiers.function && modifiers.control == modifiers.alt;
    typing && keystroke.key_char.is_some()
}

/// Prepares an application to use the design system: its fonts, its theme and
/// the keys of its text fields.
pub fn init(cx: &mut gpui::App) {
    let families = assets::register_fonts(cx);
    cx.set_global(Theme::new(Mode::Dark, families.sans, families.mono));
    components::text_field::bind_keys(cx);
}

#[cfg(test)]
mod tests {
    use super::makes_text;
    use gpui::{Keystroke, Modifiers};

    fn keystroke(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.into(),
            key_char: key_char.map(Into::into),
        }
    }

    #[test]
    fn a_key_with_a_character_makes_text_and_a_shortcut_does_not() {
        assert!(makes_text(&keystroke("a", Some("a"), Modifiers::none())));
        assert!(makes_text(&keystroke("a", Some("A"), Modifiers::shift())));
        assert!(makes_text(&keystroke(
            "space",
            Some(" "),
            Modifiers::none()
        )));
        // AltGr, as Windows reports it.
        let alt_gr = Modifiers {
            control: true,
            alt: true,
            ..Modifiers::none()
        };
        assert!(makes_text(&keystroke("0", Some("@"), alt_gr)));

        assert!(!makes_text(&keystroke("t", None, Modifiers::control())));
        assert!(!makes_text(&keystroke(
            "t",
            Some("t"),
            Modifiers::control()
        )));
        let command = Modifiers {
            platform: true,
            ..Modifiers::none()
        };
        assert!(!makes_text(&keystroke("t", Some("t"), command)));
        assert!(!makes_text(&keystroke("left", None, Modifiers::none())));
    }
}
