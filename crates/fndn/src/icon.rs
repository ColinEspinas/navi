//! The system's icons.

use gpui::{
    App, Hsla, IntoElement, Pixels, RenderOnce, SharedString, Styled as _, Window, img, px, svg,
};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// An icon, drawn in the color of the text around it unless given its own.
/// What an icon draws: one of the system's, or a picture of one colour
/// that the application serves at a path of its assets, such as a maker's
/// mark. Either takes the colour it is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Glyph {
    Icon(IconName),
    Path(SharedString),
    /// A picture in its own colours, such as a maker's mark: the colour
    /// given is not laid on it.
    Picture(SharedString),
}

impl From<IconName> for Glyph {
    fn from(name: IconName) -> Self {
        Glyph::Icon(name)
    }
}

impl Glyph {
    /// The path of its picture among the assets.
    pub fn path(&self) -> SharedString {
        match self {
            Glyph::Icon(name) => name.path().into(),
            Glyph::Path(path) | Glyph::Picture(path) => path.clone(),
        }
    }
}

#[derive(IntoElement)]
pub struct Icon {
    glyph: Glyph,
    size: Pixels,
    color: Option<Hsla>,
}

impl Icon {
    pub fn new(glyph: impl Into<Glyph>) -> Self {
        Self {
            glyph: glyph.into(),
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
        match self.glyph {
            Glyph::Picture(path) => img(path).flex_none().size(self.size).into_any_element(),
            glyph => svg()
                .path(glyph.path())
                .flex_none()
                .size(self.size)
                .text_color(color)
                .into_any_element(),
        }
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
