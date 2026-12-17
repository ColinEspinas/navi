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
//! What the server calls what it protects is not shown. Any server may say
//! anything there, and it would stand under the name of the site as if the
//! browser said it.

use engine::Credentials;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardBody, CardFooter, CardHeader,
    Elevated as _, Field, InputGroup, PasswordInput, Shape, TextField, elevation, tokens,
};
use gpui::{
    App, AppContext as _, Bounds, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Pixels, Render, SharedString, Styled as _, Window, canvas, div, px,
};
use std::rc::Rc;

const WIDTH: f32 = 320.;
/// The radius of the prompt's corners.
pub const RADIUS: f32 = tokens::RADIUS_CARD;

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

    /// The header: who asks comes first, as it is what the answer depends
    /// on.
    fn title(&self) -> String {
        match (self.host.is_empty(), self.proxy) {
            (true, false) => "A site asks you to sign in".to_string(),
            (true, true) => "A proxy asks you to sign in".to_string(),
            (false, false) => format!("{} asks you to sign in", self.site()),
            (false, true) => format!("The proxy {} asks you to sign in", self.site()),
        }
    }
}

pub enum SignInPromptEvent {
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
        Self {
            asked,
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
        let Some(act) = act(part, keys.key.as_str(), held.shift) else {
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
            .elevated(px(RADIUS), elevation(shadows.raised))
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
                        .child(
                            Field::new(
                                "sign-in-name-label",
                                "Name",
                                InputGroup::new("sign-in-name", self.name.clone()),
                            )
                            .focus(&self.name_focus),
                        )
                        .child(if self.asked.unencrypted {
                            password.helper("Your password will be sent without encryption.")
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
                            .focused(part == Some(Part::Cancel))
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
                            .focused(part == Some(Part::SignIn))
                            .on_click(
                                cx.listener(|prompt, _: &ClickEvent, _, cx| prompt.sign_in(cx)),
                            ),
                    ),
            )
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
            "example.org asks you to sign in"
        );
    }

    #[test]
    fn a_proxy_that_asks_is_said_to_be_one() {
        assert_eq!(
            asked("proxy.example", 3128, true, true).title(),
            "The proxy proxy.example:3128 asks you to sign in"
        );
        // A proxy has no port that goes without saying.
        assert_eq!(
            asked("proxy.example", 80, true, true).title(),
            "The proxy proxy.example:80 asks you to sign in"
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
        assert_eq!(
            asked("", 0, false, true).title(),
            "A site asks you to sign in"
        );
        assert_eq!(
            asked("", 0, true, true).title(),
            "A proxy asks you to sign in"
        );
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
}
