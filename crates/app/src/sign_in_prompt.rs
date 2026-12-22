//! The sign-in prompt: a server will not answer before the user says who
//! they are, and waits for a name and a password.
//!
//! It is the permission prompt's sibling: the same card over the same
//! corner of the page that is asked, with who asks in the header, the two
//! fields under it, and the answers in the footer. It decides nothing: what
//! the user gives, or that they give nothing, is told to the shell as a
//! [`SignInPromptEvent`].
//!
//! It is there to be typed in, so the keys come to it when it does, in the
//! name. Tab goes from the name to the password, the button that shows it,
//! and the answers; Enter signs in from either field; Escape gives nothing.
//! The password is hidden as it is typed, and kept nowhere: the prompt and
//! what it holds are let go once it is answered.
//!
//! The logins saved for the server are listed over the fields. The one the
//! user chooses, with a press or with Down, Up and Enter from a field, is
//! written in the fields, and they sign in: Chrome fills them by itself, but
//! nothing here is given that the user did not choose.
//!
//! What the server calls what it protects is not shown. Any server may say
//! anything there, and it would stand under the name of the site as if the
//! browser said it.

use crate::{login_list::described, passwords::Passwords};
use browser_core::passwords::{LoginOrigin, manager::Entry, manager::Offered};
use engine::Credentials;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardBody, CardFooter, CardHeader,
    Elevated as _, Field, GlideList, Icon, IconName, InputGroup, OptionRow, PasswordInput, Shape,
    TextField, TextFieldEvent, elevation, tokens,
};
use gpui::{
    App, AppContext as _, Bounds, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Pixels, Render, SharedString, Styled as _, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

const WIDTH: f32 = 320.;
/// The radius of the prompt's corners.
pub const RADIUS: f32 = tokens::RADIUS_CARD;

/// How many logins show before the list of them scrolls.
const ROWS: f32 = 4.;

/// Told where the prompt is in the window each time it is drawn.
pub type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// Who asks a page to sign in, as the prompt shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// Who asks, as the engine names them.
    pub host: String,
    pub port: u16,
    /// A proxy asks, on the way to the site, and not the site.
    pub proxy: bool,
    /// What is given travels where others on the way can read it.
    pub unencrypted: bool,
}

impl Asked {
    /// Who asks, as the user knows them: the name of the server, and its
    /// port when it is not the one such an address has by itself.
    fn site(&self) -> String {
        // A numeric address of the long kind is set apart from the port.
        let host = if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let usual = if self.unencrypted { 80 } else { 443 };
        // A proxy has no usual port. One the engine does not know is 0.
        if self.port == 0 || (!self.proxy && self.port == usual) {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    /// The address of the server, for the logins it has. None for a proxy.
    pub fn address(&self) -> Option<String> {
        if self.proxy || self.host.is_empty() {
            return None;
        }
        let scheme = if self.unencrypted { "http" } else { "https" };
        Some(format!("{scheme}://{}", self.site()))
    }

    /// The header: who asks comes first, as it is what the answer depends
    /// on.
    fn title(&self) -> String {
        match (self.host.is_empty(), self.proxy) {
            (true, false) => "Sign in to this site".to_string(),
            (true, true) => "Sign in to the proxy".to_string(),
            (false, false) => format!("Sign in to {}", self.site()),
            (false, true) => format!("Sign in to the proxy {}", self.site()),
        }
    }
}

pub enum SignInPromptEvent {
    /// The user chose this login: it is to be written in the fields.
    Chose(Entry),
    /// The user answered: with who they are, or with nothing.
    Answered(Option<Credentials>),
    /// The pointer was pressed in the prompt: the keys are for it again.
    Pressed,
    /// The keys left the prompt for something else of the shell's.
    Left,
}

/// What the keys can be on, in the order Tab goes through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Name,
    Password,
    /// The button that shows the password, and hides it again.
    Reveal,
    Cancel,
    SignIn,
}

impl Part {
    const ORDER: [Part; 5] = [
        Part::Name,
        Part::Password,
        Part::Reveal,
        Part::Cancel,
        Part::SignIn,
    ];

    fn place(self) -> usize {
        Self::ORDER
            .iter()
            .position(|part| *part == self)
            .unwrap_or(0)
    }

    /// The part after this one, and the first after the last.
    fn next(self) -> Self {
        Self::ORDER[(self.place() + 1) % Self::ORDER.len()]
    }

    /// The part before this one, and the last before the first.
    fn previous(self) -> Self {
        Self::ORDER[(self.place() + Self::ORDER.len() - 1) % Self::ORDER.len()]
    }
}

/// What a key does in the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    GoTo(Part),
    SignIn,
    Cancel,
    /// Show the password, or hide it again.
    Reveal,
}

/// What `key` does while the keys are on `part`. `None` for a key that is
/// not the prompt's: one a field types or moves its caret with.
fn act(part: Part, key: &str, shift: bool) -> Option<Act> {
    Some(match (key, part) {
        // Giving nothing is always at hand.
        ("escape", _) => Act::Cancel,
        ("tab", _) if shift => Act::GoTo(part.previous()),
        ("tab", _) => Act::GoTo(part.next()),
        ("enter", Part::Name | Part::Password) => Act::SignIn,
        ("enter" | "space", Part::SignIn) => Act::SignIn,
        ("enter" | "space", Part::Cancel) => Act::Cancel,
        ("enter" | "space", Part::Reveal) => Act::Reveal,
        // The arrows go between the answers, as in the permission prompt.
        ("left" | "right" | "up" | "down", Part::Cancel) => Act::GoTo(Part::SignIn),
        ("left" | "right" | "up" | "down", Part::SignIn) => Act::GoTo(Part::Cancel),
        _ => return None,
    })
}

pub struct SignInPrompt {
    asked: Asked,
    /// Where the logins listed come from, and the origin they are of.
    logins: Option<(Entity<Passwords>, LoginOrigin)>,
    /// The login the arrows are on.
    highlighted: Option<usize>,
    name: Entity<TextField>,
    password: Entity<TextField>,
    /// What has the keys while they are in the name, and in the password.
    name_focus: FocusHandle,
    password_focus: FocusHandle,
    /// What has the keys while they are on a button.
    buttons: FocusHandle,
    /// The button the keys are on, while `buttons` has them.
    on: Part,
    /// The field the keys were last in: they come back to it.
    last_field: Part,
    /// The keys that bring the keyboard to the prompt.
    shortcut: Option<SharedString>,
    on_bounds: BoundsHandler,
}

impl EventEmitter<SignInPromptEvent> for SignInPrompt {}

impl SignInPrompt {
    /// `shortcut` names the keys that bring the keyboard to the prompt.
    /// `on_bounds` is told where the prompt is each time it is drawn: the
    /// page under it leaves the pointer to it there.
    pub fn new(
        asked: Asked,
        logins: Option<(Entity<Passwords>, LoginOrigin)>,
        shortcut: Option<SharedString>,
        on_bounds: BoundsHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| TextField::new(window, cx));
        let password = cx.new(|cx| TextField::new(window, cx).masked(true));
        let name_focus = name.focus_handle(cx);
        let password_focus = password.focus_handle(cx);
        let buttons = cx.focus_handle();
        for part in [&name_focus, &password_focus, &buttons] {
            cx.on_blur(part, window, Self::blurred).detach();
        }
        // The button that shows the password says what it would do next.
        cx.observe(&password, |_, _, cx| cx.notify()).detach();
        // Typing is for the fields: Enter signs in with what they hold.
        for field in [&name, &password] {
            cx.subscribe(field, |prompt, _, _: &TextFieldEvent, cx| {
                prompt.highlighted = None;
                cx.notify();
            })
            .detach();
        }
        // The logins come as their managers list them.
        if let Some((passwords, _)) = &logins {
            cx.observe(passwords, |_, _, cx| cx.notify()).detach();
        }
        Self {
            asked,
            logins,
            highlighted: None,
            name,
            password,
            name_focus,
            password_focus,
            buttons,
            on: Part::Cancel,
            last_field: Part::Name,
            shortcut,
            on_bounds,
        }
    }

    /// Brings the keys to the prompt, unless they are in it already: to
    /// the name when it comes, and afterwards to the field they were last
    /// in, with what was typed there as it was left.
    pub fn take_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.part(window).is_none() {
            let field = match self.last_field {
                Part::Password => &self.password_focus,
                _ => &self.name_focus,
            };
            window.focus(field, cx);
            cx.notify();
        }
    }

    /// What the keys are on, while they are in the prompt.
    fn part(&self, window: &Window) -> Option<Part> {
        if self.name_focus.is_focused(window) {
            Some(Part::Name)
        } else if self.password_focus.is_focused(window) {
            Some(Part::Password)
        } else if self.buttons.is_focused(window) {
            Some(self.on)
        } else {
            None
        }
    }

    /// The logins listed.
    fn offered(&self, cx: &App) -> Vec<Offered> {
        self.logins
            .as_ref()
            .map(|(passwords, origin)| passwords.read(cx).offered(origin).0)
            .unwrap_or_default()
    }

    /// Writes the login the user chose in the fields. The keys go to the
    /// password: Enter signs in.
    pub fn fill(
        &mut self,
        name: &str,
        password: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.name
            .update(cx, |field, cx| field.set_text(name.to_string(), cx));
        self.password
            .update(cx, |field, cx| field.set_text(password.to_string(), cx));
        self.highlighted = None;
        self.go_to(Part::Password, window, cx);
    }

    fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(login) = self.offered(cx).into_iter().nth(row) {
            cx.emit(SignInPromptEvent::Chose(login.entry));
        }
    }

    fn go_to(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        match part {
            Part::Name => enter(&self.name, window, cx),
            Part::Password => enter(&self.password, window, cx),
            Part::Reveal | Part::Cancel | Part::SignIn => {
                self.on = part;
                window.focus(&self.buttons, cx);
            }
        }
        cx.notify();
    }

    /// One of the prompt's parts no longer has the keys.
    fn blurred(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The window going behind another takes nothing from the prompt:
        // the keys are found where they were when it comes back.
        if window.is_window_active() && self.part(window).is_none() {
            cx.emit(SignInPromptEvent::Left);
        }
    }

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        let credentials = Credentials {
            name: self.name.read(cx).text().to_string(),
            password: self.password.read(cx).text().to_string(),
        };
        cx.emit(SignInPromptEvent::Answered(Some(credentials)));
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let held = &keys.modifiers;
        if held.control || held.alt || held.platform {
            return;
        }
        let Some(part) = self.part(window) else {
            return;
        };
        if matches!(part, Part::Name | Part::Password) {
            let rows = self.offered(cx).len();
            let on = self.highlighted.filter(|row| *row < rows);
            match (keys.key.as_str(), on) {
                ("down", _) if rows > 0 => {
                    self.highlighted = Some(on.map_or(0, |row| (row + 1) % rows));
                }
                ("up", _) if rows > 0 => {
                    self.highlighted = Some(on.map_or(rows - 1, |row| (row + rows - 1) % rows));
                }
                ("enter", Some(row)) => self.choose(row, cx),
                _ => return self.act_on(part, event, window, cx),
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        self.act_on(part, event, window, cx);
    }

    fn act_on(
        &mut self,
        part: Part,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keys = &event.keystroke;
        let Some(act) = act(part, keys.key.as_str(), keys.modifiers.shift) else {
            return;
        };
        cx.stop_propagation();
        match act {
            Act::GoTo(part) => self.go_to(part, window, cx),
            Act::SignIn => self.sign_in(cx),
            Act::Cancel => cx.emit(SignInPromptEvent::Answered(None)),
            Act::Reveal => PasswordInput::toggle(&self.password, cx),
        }
    }
}

/// Gives the keys to `field`, with what it holds selected: what is typed
/// next replaces it, as in a field the keys come to.
fn enter(field: &Entity<TextField>, window: &mut Window, cx: &mut App) {
    let focus = field.focus_handle(cx);
    window.focus(&focus, cx);
    field.update(cx, |field, cx| field.select_all(cx));
}

impl Render for SignInPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let part = self.part(window);
        if let Some(field @ (Part::Name | Part::Password)) = part {
            self.last_field = field;
        }
        let on_bounds = self.on_bounds.clone();
        let header = CardHeader::new(self.asked.title());
        let offered = self.offered(cx);
        let highlighted = self.highlighted.filter(|row| *row < offered.len());
        let logins = (!offered.is_empty()).then(|| {
            let prompt = cx.weak_entity();
            let mut list = GlideList::new("sign-in-logins", px(OptionRow::HEIGHT_MD))
                .radius(px(OptionRow::RADIUS))
                .max_height(px(OptionRow::HEIGHT_MD * ROWS))
                .highlighted(highlighted)
                .on_point(move |row, _, cx| {
                    let _ = prompt.update(cx, |prompt, cx| {
                        prompt.highlighted = Some(row);
                        cx.notify();
                    });
                });
            for (at, login) in offered.iter().enumerate() {
                let name = match login.entry.username.as_str() {
                    "" => "No username".to_string(),
                    name => name.to_string(),
                };
                let row = OptionRow::new(("sign-in-login", at), name)
                    .height(OptionRow::HEIGHT_MD)
                    .leading(Icon::new(IconName::User).size(px(14.)))
                    .description(described(login))
                    .description_stays()
                    .on_click(
                        cx.listener(move |prompt, _: &ClickEvent, _, cx| prompt.choose(at, cx)),
                    );
                list = list.row(("sign-in-login-slot", at), row);
            }
            // The text of the rows stands in line with the fields' edge.
            div()
                .mx(px(-tokens::SPACE_2))
                .mt(px(-tokens::SPACE_2))
                .child(list)
        });
        let password = Field::new(
            "sign-in-password-label",
            "Password",
            PasswordInput::new("sign-in-password", self.password.clone())
                .shape(Shape::Rounded)
                .button_focused(part == Some(Part::Reveal)),
        )
        .focus(&self.password_focus);

        div()
            .id("sign-in-prompt")
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(SignInPromptEvent::Pressed)),
            )
            .relative()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            // A press in the prompt is not one in the page under it.
            .occlude()
            // Where the prompt is: the page leaves the pointer to it there.
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            // What has the keys while they are on a button. It takes no
            // room, and no press: one beside the fields leaves the keys
            // where they are.
            .child(div().track_focus(&self.buttons).absolute().size_0())
            .child(match self.shortcut.clone() {
                Some(shortcut) => header.keys(shortcut),
                None => header,
            })
            .child(
                CardBody::new().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_3))
                        .when_some(logins, |body, logins| body.child(logins))
                        .child(
                            Field::new(
                                "sign-in-name-label",
                                "User name",
                                InputGroup::new("sign-in-name", self.name.clone()),
                            )
                            .focus(&self.name_focus),
                        )
                        .child(if self.asked.unencrypted {
                            password.helper("This connection isn't secure. Your password will be sent unencrypted.")
                        } else {
                            password
                        }),
                ),
            )
            .child(
                CardFooter::new()
                    // Every answer stands at the end, as in fndn's dialogs.
                    .child(div().flex_1())
                    .child(
                        Button::new("sign-in-cancel")
                            .label("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .tab_stop(false).focused(part == Some(Part::Cancel))
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(SignInPromptEvent::Answered(None))
                            })),
                    )
                    .child(
                        // The one thing the prompt is for.
                        Button::new("sign-in-give")
                            .label("Sign in")
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .tab_stop(false).focused(part == Some(Part::SignIn))
                            .on_click(
                                cx.listener(|prompt, _: &ClickEvent, _, cx| prompt.sign_in(cx)),
                            ),
                    ),
            )
            // Over the footer: its fill stops at the ring.
            .elevated(px(RADIUS), elevation(shadows.raised))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(host: &str, port: u16, proxy: bool, unencrypted: bool) -> Asked {
        Asked {
            host: host.to_string(),
            port,
            proxy,
            unencrypted,
        }
    }

    #[test]
    fn who_asks_is_named_first() {
        assert_eq!(
            asked("example.org", 443, false, false).title(),
            "Sign in to example.org"
        );
    }

    #[test]
    fn a_proxy_that_asks_is_said_to_be_one() {
        assert_eq!(
            asked("proxy.example", 3128, true, true).title(),
            "Sign in to the proxy proxy.example:3128"
        );
        // A proxy has no port that goes without saying.
        assert_eq!(
            asked("proxy.example", 80, true, true).title(),
            "Sign in to the proxy proxy.example:80"
        );
    }

    #[test]
    fn the_port_is_said_when_it_is_not_the_one_the_address_has_by_itself() {
        assert_eq!(
            asked("example.org", 443, false, false).site(),
            "example.org"
        );
        assert_eq!(asked("example.org", 80, false, true).site(), "example.org");
        assert_eq!(
            asked("example.org", 8443, false, false).site(),
            "example.org:8443"
        );
        assert_eq!(
            asked("localhost", 8080, false, true).site(),
            "localhost:8080"
        );
        // The port of the other kind of address is not this one's.
        assert_eq!(
            asked("example.org", 80, false, false).site(),
            "example.org:80"
        );
        assert_eq!(
            asked("example.org", 443, false, true).site(),
            "example.org:443"
        );
    }

    #[test]
    fn a_port_the_engine_does_not_know_is_not_said() {
        assert_eq!(asked("example.org", 0, false, true).site(), "example.org");
    }

    #[test]
    fn a_long_numeric_address_is_set_apart_from_its_port() {
        assert_eq!(asked("::1", 8080, false, true).site(), "[::1]:8080");
        assert_eq!(asked("[::1]", 8080, false, true).site(), "[::1]:8080");
    }

    #[test]
    fn someone_without_a_name_still_asks() {
        assert_eq!(asked("", 0, false, true).title(), "Sign in to this site");
        assert_eq!(asked("", 0, true, true).title(), "Sign in to the proxy");
    }

    #[test]
    fn tab_goes_around_the_parts_from_the_name() {
        let mut part = Part::Name;
        let mut seen = Vec::new();
        for _ in 0..Part::ORDER.len() {
            seen.push(part);
            part = match act(part, "tab", false) {
                Some(Act::GoTo(next)) => next,
                other => panic!("Tab went nowhere: {other:?}"),
            };
        }
        assert_eq!(seen, Part::ORDER);
        assert_eq!(part, Part::Name);
        for part in Part::ORDER {
            assert_eq!(
                act(part.next(), "tab", true),
                Some(Act::GoTo(part)),
                "Shift and Tab go back from after {part:?}"
            );
        }
    }

    #[test]
    fn enter_signs_in_from_either_field() {
        assert_eq!(act(Part::Name, "enter", false), Some(Act::SignIn));
        assert_eq!(act(Part::Password, "enter", false), Some(Act::SignIn));
        assert_eq!(act(Part::SignIn, "enter", false), Some(Act::SignIn));
        assert_eq!(act(Part::SignIn, "space", false), Some(Act::SignIn));
    }

    #[test]
    fn escape_gives_nothing_wherever_the_keys_are() {
        for part in Part::ORDER {
            assert_eq!(act(part, "escape", false), Some(Act::Cancel));
        }
    }

    #[test]
    fn a_button_does_what_it_says_and_not_what_the_fields_do() {
        assert_eq!(act(Part::Cancel, "enter", false), Some(Act::Cancel));
        assert_eq!(act(Part::Cancel, "space", false), Some(Act::Cancel));
        assert_eq!(act(Part::Reveal, "enter", false), Some(Act::Reveal));
        assert_eq!(act(Part::Reveal, "space", false), Some(Act::Reveal));
    }

    #[test]
    fn the_keys_of_a_field_are_left_to_it() {
        for part in [Part::Name, Part::Password] {
            for key in ["space", "left", "right", "home", "a", "backspace"] {
                assert_eq!(act(part, key, false), None, "{key} in {part:?}");
            }
        }
    }

    #[test]
    fn the_arrows_go_between_the_answers() {
        assert_eq!(
            act(Part::Cancel, "right", false),
            Some(Act::GoTo(Part::SignIn))
        );
        assert_eq!(
            act(Part::SignIn, "left", false),
            Some(Act::GoTo(Part::Cancel))
        );
        assert_eq!(act(Part::Reveal, "right", false), None);
    }

    #[test]
    fn the_logins_are_those_of_the_origin_that_asks() {
        let address = |host, port, proxy, unencrypted| {
            let address = asked(host, port, proxy, unencrypted).address()?;
            Some(LoginOrigin::of(&address)?.to_string())
        };
        assert_eq!(
            address("example.org", 443, false, false).as_deref(),
            Some("https://example.org")
        );
        assert_eq!(
            address("localhost", 8080, false, true).as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(
            address("::1", 8080, false, true).as_deref(),
            Some("http://[::1]:8080")
        );
        // A proxy is on the way to every site, and is none.
        assert_eq!(address("proxy.example", 3128, true, true), None);
    }
}
