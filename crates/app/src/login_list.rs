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
//!
//! The passkeys that can answer the page come first, apart from the logins.
//! While the page waits for one, the last row uses one that is not here: a
//! phone's, or a security key's.
//!
//! Under a field for a one-time code, each row offers the code of a login.
//! Under one for a new password, the list offers a strong one, shown whole
//! as Safari and Chrome show it, another in its place, and says where it is
//! kept.
//!
//! The list is as wide as its field, or wider for its longest row to be
//! read, up to a limit. Past it the name is cut and not the place: two
//! logins of one name are told apart by where they are.

use browser_core::passwords::{
    Secret,
    local::Draft,
    manager::{ManagerId, Offered},
};
use engine::Passkey;
use fndn::{
    ActiveTheme as _, Elevated as _, GlideList, Icon, IconName, OptionRow, elevation, tokens,
};
use gpui::{
    App, Bounds, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels,
    RenderOnce, SharedString, Styled as _, TextRun, Window, canvas, div,
    prelude::FluentBuilder as _, px,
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
    /// A passkey the page can be answered with.
    Passkey(Passkey),
    /// A passkey of a phone or a security key.
    PasskeyElsewhere,
    Login(Offered),
    /// The one-time code of this login.
    Code(Offered),
    /// A strong password for the field, or the one it holds already.
    Strong {
        password: Secret,
        held: bool,
    },
    /// Another strong password in place of the one shown.
    Another,
    /// A password made for a form that was never known to be taken.
    Draft(Draft),
    /// The manager is locked, or its approval ran out.
    Unlock(ManagerId),
}

/// The groups of the list, with a rule between them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Passkeys,
    Logins,
    /// What is to be told apart from the logins of the page.
    Apart,
    Elsewhere,
}

/// How a row is drawn.
struct Face {
    icon: IconName,
    name: SharedString,
    description: SharedString,
    /// The description is a password.
    mono: bool,
}

impl Row {
    fn group(&self) -> Group {
        match self {
            Row::Passkey(_) => Group::Passkeys,
            Row::PasskeyElsewhere => Group::Elsewhere,
            Row::Login(login) | Row::Code(login) if login.same_site => Group::Apart,
            Row::Unlock(_) | Row::Draft(_) => Group::Apart,
            Row::Login(_) | Row::Code(_) | Row::Strong { .. } | Row::Another => Group::Logins,
        }
    }

    fn face(&self) -> Face {
        let face = |icon, name: String, description: SharedString| Face {
            icon,
            name: name.into(),
            description,
            mono: false,
        };
        match self {
            Row::Passkey(passkey) => {
                let names = [&passkey.user_name, &passkey.display_name];
                let name = names.into_iter().find(|name| !name.trim().is_empty());
                let name = name.map_or("No username", |name| name.trim());
                face(IconName::Key, name.to_string(), passkey_place(passkey))
            }
            Row::PasskeyElsewhere => face(
                IconName::DeviceMobile,
                "Use a passkey from another device".into(),
                SharedString::default(),
            ),
            Row::Login(login) => {
                let name = match login.entry.username.as_str() {
                    "" => "No username".to_string(),
                    name => name.to_string(),
                };
                face(IconName::User, name, described(login))
            }
            Row::Code(login) => {
                let of = match login.entry.username.as_str() {
                    "" => login.site.as_str(),
                    name => name,
                };
                face(IconName::Clock, format!("Code for {of}"), described(login))
            }
            Row::Strong { password, held } => {
                let (icon, name) = match held {
                    true => (IconName::Check, "In the field"),
                    false => (IconName::MagicWand, "Strong password"),
                };
                Face {
                    mono: true,
                    ..face(icon, name.into(), password.expose().to_string().into())
                }
            }
            Row::Another => face(
                IconName::ArrowClockwise,
                "Suggest another".into(),
                SharedString::default(),
            ),
            Row::Draft(draft) => {
                let name = match draft.username.as_str() {
                    "" => "Unsaved password".to_string(),
                    name => format!("Unsaved password for {name}"),
                };
                let clock = browser_core::calendar::Clock {
                    now: crate::system::now(),
                    utc_offset: crate::system::utc_offset(),
                };
                let made = clock.day_name(clock.day_of(draft.made));
                face(IconName::ClockCounterClockwise, name, made.into())
            }
            Row::Unlock(manager) => face(
                IconName::Lock,
                format!("Unlock {}", manager.name()),
                SharedString::default(),
            ),
        }
    }
}

impl Face {
    /// The room it takes across to be read whole.
    fn width(&self, window: &Window, cx: &App) -> f32 {
        let measured = |text: &SharedString, size: f32, family: SharedString| {
            if text.is_empty() {
                return 0.;
            }
            let run = TextRun {
                len: text.len(),
                font: gpui::font(family),
                color: cx.theme().colors().ink.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(text.clone(), px(size), &[run], None);
            f32::from(line.width).ceil() + tokens::SPACE_2
        };
        let family = cx.theme().font_family();
        let mono = cx.theme().mono_family();
        let of_description = if self.mono { mono } else { family.clone() };
        // The icon, and the room at both ends of the row.
        16. + tokens::SPACE_2 * 2.
            + measured(&self.name, tokens::TEXT_DENSE, family)
            + measured(&self.description, tokens::TEXT_XS, of_description)
            // The room round the rows, and a pixel for what is rounded.
            + tokens::SPACE_1 * 2.
            + 1.
    }
}

#[derive(IntoElement)]
pub struct LoginList {
    rows: Vec<Row>,
    /// What is said under the rows.
    note: Option<SharedString>,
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
            note: None,
            width: field_width,
            highlighted: None,
            on_choose,
            on_point,
            on_press,
            on_bounds,
        }
    }

    pub fn note(mut self, note: Option<&'static str>) -> Self {
        self.note = note.map(Into::into);
        self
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

/// What a passkey's row says after the name. Chromium says where it is kept
/// after a word for "passkey" and a dot of its own, and with no dot when it
/// cannot name the place ("Use device sign-in").
fn passkey_place(passkey: &Passkey) -> SharedString {
    let place = passkey.kept_in.rsplit_once('•');
    match place.map(|(_, place)| place.trim()) {
        None | Some("") => "Passkey".into(),
        // Chromium's own store, which it calls the user's Chrome profile.
        Some(place) if place.contains("Chrome") => "Passkey · This device".into(),
        Some(place) => format!("Passkey · {place}").into(),
    }
}

impl RenderOnce for LoginList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let on_point = self.on_point.clone();
        let faces: Vec<(Group, Face)> = self
            .rows
            .iter()
            .map(|row| (row.group(), row.face()))
            .collect();
        let width = faces
            .iter()
            .map(|(_, face)| face.width(window, cx))
            .fold(self.width, f32::max)
            .clamp(MIN_WIDTH, MAX_WIDTH);
        let mut list = GlideList::new("login-list-rows", px(OptionRow::HEIGHT_MD))
            .radius(px(OptionRow::RADIUS))
            .rule_bleed(px(tokens::SPACE_1))
            .highlighted(self.highlighted)
            .on_point(move |row, window, cx| on_point(row, window, cx));
        let mut before = None;
        for (at, (group, face)) in faces.into_iter().enumerate() {
            if before.is_some_and(|before| before != group) {
                list = list.rule();
            }
            before = Some(group);
            let on_choose = self.on_choose.clone();
            let row = OptionRow::new(("login", at), face.name)
                .height(OptionRow::HEIGHT_MD)
                .leading(Icon::new(face.icon).size(px(14.)))
                .when(!face.description.is_empty(), |row| {
                    row.description(face.description).description_stays()
                })
                .when(face.mono, OptionRow::description_mono)
                .on_click(move |_, window, cx| on_choose(at, window, cx));
            list = list.row(("login-slot", at), row);
        }
        let on_bounds = self.on_bounds;
        let on_press = self.on_press;
        div()
            .id("login-list")
            .occlude()
            .relative()
            .w(px(width))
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
            .when_some(self.note, |panel, note| {
                panel
                    // Edge to edge, as the rules between the rows.
                    .child(
                        div()
                            .h(px(1.))
                            .mx(px(-tokens::SPACE_1))
                            .my(px(tokens::SPACE_1))
                            .bg(colors.line),
                    )
                    .child(
                        div()
                            .px(px(tokens::SPACE_2))
                            .py(px(6.))
                            .text_size(px(tokens::TEXT_XS))
                            .line_height(px(16.))
                            .text_color(colors.ink_2)
                            .child(note),
                    )
            })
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

    #[test]
    fn a_field_of_codes_is_offered_codes() {
        let face = Row::Code(offered(ManagerId::Local, false)).face();
        assert_eq!(face.name, "Code for ada");
        assert_eq!(face.description, "This device");
        let mut nameless = offered(ManagerId::Local, false);
        nameless.entry.username.clear();
        assert_eq!(
            Row::Code(nameless).face().name,
            "Code for accounts.example.com"
        );
    }

    #[test]
    fn a_passkey_says_who_it_is_for_and_where_it_is_kept() {
        let face = |user_name: &str, display_name: &str, kept_in: &str| {
            let face = Row::Passkey(Passkey {
                id: "AQID".into(),
                user_name: user_name.into(),
                display_name: display_name.into(),
                kept_in: kept_in.into(),
            })
            .face();
            (face.name.to_string(), face.description.to_string())
        };
        let said = |name: &str, place: &str| (name.to_string(), place.to_string());
        assert_eq!(
            face("ada@example.com", "Ada", "Passkey • Windows Hello"),
            said("ada@example.com", "Passkey · Windows Hello")
        );
        assert_eq!(
            face(" ", "Ada", "Passkey • your Chrome Profile"),
            said("Ada", "Passkey · This device")
        );
        assert_eq!(
            face("", "", "Passkey • 1Password"),
            said("No username", "Passkey · 1Password")
        );
        assert_eq!(
            face("ada", "", "Use device sign-in"),
            said("ada", "Passkey")
        );
    }

    #[test]
    fn a_strong_password_is_shown_whole() {
        let face = Row::Strong {
            password: "xifbeg-4unrid-Kovwaq".into(),
            held: false,
        }
        .face();
        assert_eq!(face.name, "Strong password");
        assert_eq!(face.description, "xifbeg-4unrid-Kovwaq");
        assert!(face.mono);
    }
}
