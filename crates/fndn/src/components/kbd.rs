//! kbd — a keyboard hint, one or more keys.

use crate::{ActiveTheme as _, Elevated as _, components::button::edge_of, elevation, tokens};
use gpui::{
    App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div, px,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KbdVariant {
    /// Each key a small key edged by a line: palettes, documentation.
    #[default]
    Boxed,
    /// Text in the surrounding color: tooltips, menu rows.
    Plain,
}

#[derive(IntoElement)]
pub struct Kbd {
    keys: SharedString,
    variant: KbdVariant,
}

impl Kbd {
    /// `keys` names the keys joined by `+`, as in `Ctrl+Shift+T`.
    pub fn new(keys: impl Into<SharedString>) -> Self {
        Self {
            keys: keys.into(),
            variant: KbdVariant::default(),
        }
    }

    pub fn variant(mut self, variant: KbdVariant) -> Self {
        self.variant = variant;
        self
    }
}

impl RenderOnce for Kbd {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        match self.variant {
            KbdVariant::Plain => div()
                .flex_none()
                .text_size(px(tokens::TEXT_2XS))
                .child(SharedString::from(plain(&self.keys))),
            KbdVariant::Boxed => div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .children(self.keys.split('+').map(|key| {
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(5.))
                        .rounded(px(tokens::RADIUS_CHIP))
                        .bg(colors.surface)
                        // Flat like a button, edged by a line: see [`edge_of`].
                        .elevated(px(tokens::RADIUS_CHIP), edge_of(elevation(shadows.btn)))
                        .font_family(cx.theme().mono_family())
                        .text_size(px(tokens::TEXT_2XS))
                        .text_color(colors.ink_2)
                        .child(SharedString::from(key.to_string()))
                })),
        }
    }
}

/// The signs a Mac's keyboard has for the keys that are held.
const MAC_SIGNS: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];

/// A chord as plain text. Keys named by words are joined by `+`, as
/// written. A Mac's signs stand against the key they are held with, as its
/// menus write them: `⇧⌘T`.
fn plain(keys: &str) -> String {
    if !keys.contains(MAC_SIGNS) {
        return keys.to_string();
    }
    let mut text: String = keys.split('+').collect();
    // The key itself may be the plus.
    if keys.ends_with("++") || keys == "+" {
        text.push('+');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn a_mac_s_signs_stand_against_their_key() {
        assert_eq!(plain("⌘+T"), "⌘T");
        assert_eq!(plain("⇧+⌘+T"), "⇧⌘T");
        assert_eq!(plain("⌃+Tab"), "⌃Tab");
        assert_eq!(plain("⌘++"), "⌘+");
    }

    #[test]
    fn keys_named_by_words_stay_joined_as_written() {
        assert_eq!(plain("Ctrl+Shift+T"), "Ctrl+Shift+T");
        assert_eq!(plain("Esc"), "Esc");
        assert_eq!(plain("Ctrl++"), "Ctrl++");
    }
}
