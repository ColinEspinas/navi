//! The system's icons.

use gpui::{App, Hsla, IntoElement, Pixels, RenderOnce, Styled as _, Window, px, svg};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// An icon, drawn in the color of the text around it unless given its own.
#[derive(IntoElement)]
pub struct Icon {
    name: IconName,
    size: Pixels,
    color: Option<Hsla>,
}

impl Icon {
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            size: px(16.),
            color: None,
        }
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or_else(|| window.text_style().color);
        svg()
            .path(self.name.path())
            .flex_none()
            .size(self.size)
            .text_color(color)
    }
}

#[cfg(test)]
mod tests {
    use super::IconName;

    #[test]
    fn an_icon_is_found_by_the_name_fndn_gives_it() {
        assert_eq!(IconName::named("check-circle"), Some(IconName::CheckCircle));
        assert_eq!(IconName::named("CheckCircle"), None);
        assert_eq!(IconName::named("rocket"), None);
    }
}
