//! The list of logins under a login field of a page: the user went into
//! the field, and the browser offers what it has for the page's origin, to
//! fill the form with the one they choose.
//!
//! It is a menu's panel, anchored under the field: an option row for each
//! login, its name and where it comes from. The logins kept for other parts
//! of the same site come after a rule, and say which part: they are never
//! filled but by the user's choice. It keeps nothing: the shell says what
//! is in it and hears what is chosen.

use browser_core::passwords::source::{Offered, SourceId};
use fndn::{
    ActiveTheme as _, Elevated as _, GlideList, Icon, IconName, OptionRow, elevation, tokens,
};
use gpui::{
    App, Bounds, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels,
    RenderOnce, SharedString, Styled as _, Window, canvas, div, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

/// The least and the most room the list takes across.
pub const MIN_WIDTH: f32 = 240.;
pub const MAX_WIDTH: f32 = 360.;
/// The space between the field and the list.
pub const GAP: f32 = 4.;
/// The radius of the list's corners.
pub const RADIUS: f32 = tokens::RADIUS_CARD;

pub type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;
pub type RowHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
pub type PressHandler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct LoginList {
    logins: Vec<Offered>,
    width: f32,
    highlighted: Option<usize>,
    on_choose: RowHandler,
    on_point: RowHandler,
    on_press: PressHandler,
    on_bounds: BoundsHandler,
}

impl LoginList {
    /// `on_press` is told as soon as the pointer goes down in the list,
    /// before the page hears it left its field.
    pub fn new(
        logins: Vec<Offered>,
        field_width: f32,
        on_choose: RowHandler,
        on_point: RowHandler,
        on_press: PressHandler,
        on_bounds: BoundsHandler,
    ) -> Self {
        Self {
            logins,
            width: field_width.clamp(MIN_WIDTH, MAX_WIDTH),
            highlighted: None,
            on_choose,
            on_point,
            on_press,
            on_bounds,
        }
    }

    pub fn highlighted(mut self, row: Option<usize>) -> Self {
        self.highlighted = row;
        self
    }
}

/// What a row says after the name: where the login comes from, and the
/// part of the site it was kept for when it is another.
pub fn described(login: &Offered) -> SharedString {
    match (login.same_site, login.source) {
        (false, SourceId::Navi) => "".into(),
        (false, source) => source.name().into(),
        (true, SourceId::Navi) => login.site.clone().into(),
        (true, source) => format!("{} · {}", login.site, source.name()).into(),
    }
}

impl RenderOnce for LoginList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let on_point = self.on_point.clone();
        let mut list = GlideList::new("login-list-rows", px(OptionRow::HEIGHT_MD))
            .radius(px(OptionRow::RADIUS))
            .rule_bleed(px(tokens::SPACE_1))
            .highlighted(self.highlighted)
            .on_point(move |row, window, cx| on_point(row, window, cx));
        let mut ruled = false;
        for (at, login) in self.logins.iter().enumerate() {
            if login.same_site && !ruled && at > 0 {
                list = list.rule();
            }
            ruled |= login.same_site;
            let on_choose = self.on_choose.clone();
            let name: SharedString = if login.username.is_empty() {
                "No user name".into()
            } else {
                login.username.clone().into()
            };
            let description = described(login);
            let row = OptionRow::new(("login", at), name)
                .height(OptionRow::HEIGHT_MD)
                .leading(Icon::new(IconName::User).size(px(14.)))
                .when(!description.is_empty(), |row| row.description(description))
                .on_click(move |_, window, cx| on_choose(at, window, cx));
            list = list.row(("login-slot", at), row);
        }
        let on_bounds = self.on_bounds;
        let on_press = self.on_press;
        div()
            .id("login-list")
            .occlude()
            .relative()
            .w(px(self.width))
            .p(px(tokens::SPACE_1))
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .elevated_around(px(RADIUS), elevation(shadows.raised))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| on_press(window, cx))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(source: SourceId, same_site: bool) -> Offered {
        Offered {
            source,
            key: "1".into(),
            username: "ada".into(),
            site: "accounts.example.com".into(),
            same_site,
        }
    }

    #[test]
    fn a_row_says_where_its_login_comes_from_when_it_is_not_the_page_s_own() {
        assert_eq!(described(&offered(SourceId::Navi, false)), "");
        assert_eq!(described(&offered(SourceId::Bitwarden, false)), "Bitwarden");
        assert_eq!(
            described(&offered(SourceId::Navi, true)),
            "accounts.example.com"
        );
        assert_eq!(
            described(&offered(SourceId::OnePassword, true)),
            "accounts.example.com · 1Password"
        );
    }
}
