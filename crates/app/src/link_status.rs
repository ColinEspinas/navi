//! The address of the link under the pointer, told in a small pill at the
//! bottom left corner of the page it is in, as browsers tell it where their
//! status bubble is.
//!
//! It is a tooltip of fndn's in its colours and its size, on one line: an
//! address too long for it is cut short at its end. It comes as a tooltip
//! does and leaves faster once the pointer left the link; going from one
//! link to the next changes its words where it is. It only fades, so
//! reduced motion has nothing to take from it. It takes no pointer: the
//! page under it keeps the link it is over.

use fndn::{
    ActiveTheme as _, Elevated as _,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    App, BoxShadow, Div, ElementId, FontWeight, ParentElement as _, SharedString, Styled as _,
    Window, div, point, px, relative,
};

/// How far from the page's corner the pill stands: as far as the page is
/// from the shell around it.
const INSET: f32 = tokens::SPACE_2;
/// The most of the page's width it takes.
const WIDEST: f32 = 0.6;

/// The link the pointer is over in a page, as its pill tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkStatus {
    /// The link's address.
    pub address: SharedString,
    /// The pointer is on the link. Off it, the pill fades away, telling
    /// the address it told.
    pub showing: bool,
}

/// The pill, set in the bottom left corner of the element it is a child
/// of, which is positioned. Nothing once it has faded away.
pub fn pill(status: LinkStatus, key: ElementId, window: &mut Window, cx: &mut App) -> Option<Div> {
    let shown = motion::follow_from(
        key,
        0.,
        if status.showing { 1. } else { 0. },
        if status.showing {
            Timing::TOOLTIP
        } else {
            Timing::FAST_OUT
        },
        window,
        cx,
    );
    if shown <= 0. {
        return None;
    }
    let colors = cx.theme().colors();
    Some(
        div()
            .absolute()
            .left(px(INSET))
            .bottom(px(INSET))
            .max_w(relative(WIDEST))
            .opacity(shown)
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(tokens::RADIUS_CHIP))
                    .bg(colors.tooltip_bg)
                    .text_color(colors.tooltip_fg)
                    .text_size(px(tokens::TEXT_XS))
                    .font_family(cx.theme().font_family())
                    .font_weight(FontWeight::MEDIUM)
                    // The hairline fndn's tooltip has around it.
                    .elevated_around(
                        px(tokens::RADIUS_CHIP),
                        vec![BoxShadow {
                            color: colors.tooltip_border.into(),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(1.),
                            inset: false,
                        }],
                    )
                    .truncate()
                    .child(status.address),
            ),
    )
}

/// What the pill says of `url`: the address as it is, but for the scheme
/// of a web page, which says nothing the page does not.
pub fn told(url: &str) -> SharedString {
    let shown = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    shown.to_string().into()
}

/// Whether a link may be peeked at: an address of the web. What a script
/// runs, a mail to write or another program's link is not a page to show.
pub fn peekable(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_tells_an_address_without_the_scheme_of_a_web_page() {
        assert_eq!(told("https://example.org/a?b=c"), "example.org/a?b=c");
        assert_eq!(told("http://example.org/"), "example.org/");
        assert_eq!(
            told("mailto:someone@example.org"),
            "mailto:someone@example.org"
        );
    }

    #[test]
    fn only_a_link_to_the_web_is_peeked_at() {
        assert!(peekable("https://example.org/"));
        assert!(peekable("http://example.org/"));
        assert!(!peekable("javascript:void(0)"));
        assert!(!peekable("mailto:someone@example.org"));
    }
}
