//! The list of logins under a login field of a page: the user went into
//! the field, and the browser offers what it has for the page's origin, to
//! fill the form with the one they choose.
//!
//! It is a menu's panel, anchored under the field: an option row for each
//! login, its name and the manager it is in. The logins kept for other
//! parts of the same site come after a rule, and say which part: they are
//! never filled but by the user's choice. A manager that is locked has one
//! row of its own, to unlock it. It keeps nothing: the shell says what is
//! in it and hears what is chosen.

use browser_core::passwords::manager::{ManagerId, Offered};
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

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Login(Offered),
    /// The manager is locked, or its approval ran out.
    Unlock(ManagerId),
}

#[derive(IntoElement)]
pub struct LoginList {
    rows: Vec<Row>,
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
        rows: Vec<Row>,
        field_width: f32,
        on_choose: RowHandler,
        on_point: RowHandler,
        on_press: PressHandler,
        on_bounds: BoundsHandler,
    ) -> Self {
        Self {
            rows,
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

/// What a row says after the name: the manager the login is in, and the
/// part of the site it was kept for when it is another.
pub fn described(login: &Offered) -> SharedString {
    let manager = login.entry.manager.name();
    if login.same_site {
        format!("{} · {manager}", login.site).into()
    } else {
        manager.into()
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
        for (at, row) in self.rows.iter().enumerate() {
            let apart = match row {
                Row::Login(login) => login.same_site,
                Row::Unlock(_) => true,
            };
            if apart && !ruled && at > 0 {
                list = list.rule();
            }
            ruled |= apart;
            let on_choose = self.on_choose.clone();
            let (name, description, icon): (SharedString, SharedString, IconName) = match row {
                Row::Login(login) => (
                    if login.entry.username.is_empty() {
                        "No username".into()
                    } else {
                        login.entry.username.clone().into()
                    },
                    described(login),
                    IconName::User,
                ),
                Row::Unlock(manager) => (
                    format!("Unlock {}", manager.name()).into(),
                    SharedString::default(),
                    IconName::Lock,
                ),
            };
            let row = OptionRow::new(("login", at), name)
                .height(OptionRow::HEIGHT_MD)
                .leading(Icon::new(icon).size(px(14.)))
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
    use browser_core::passwords::manager::Entry;

    fn offered(manager: ManagerId, same_site: bool) -> Offered {
        Offered {
            entry: Entry {
                manager,
                id: "1".into(),
                vault: None,
                title: String::new(),
                username: "ada".into(),
                origins: Vec::new(),
            },
            site: "accounts.example.com".into(),
            same_site,
        }
    }

    #[test]
    fn a_row_says_which_manager_has_the_login_and_for_which_part_of_the_site() {
        assert_eq!(
            described(&offered(ManagerId::Bitwarden, false)),
            "Bitwarden"
        );
        assert_eq!(
            described(&offered(ManagerId::OnePassword, true)),
            "accounts.example.com · 1Password"
        );
    }
}
