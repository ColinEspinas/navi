//! The dialog prompt: a page says or asks something through the browser, and
//! waits for the answer.
//!
//! It is the sign-in prompt's sibling: the same card over the same corner of
//! the page that speaks, with who speaks in the header, the page's words
//! under it, and the answers in the footer. It decides nothing: what the
//! user answers is told to the shell as a [`DialogPromptEvent`].
//!
//! The page waits, so the keys come to the prompt when it does: to the line
//! to type when it asks for one, and to the answer that agrees otherwise.
//! Enter agrees, Escape does not, Tab goes through what there is.
//!
//! The words are the page's, and any page may say anything. They stand
//! under the name of the site that says them, are cut where they run too
//! long, and scroll in a body that never outgrows the page's corner. A page
//! that asks again is one the user may stop from asking: the prompt then
//! offers it, and [`Patience`] remembers what was chosen.
//!
//! One question is the browser's own, put in the same prompt: whether an
//! app link the page followed is to be opened in another program. The
//! prompt then offers to open every link of its scheme without asking.

use browser_core::TabId;
use engine::{Dialog, DialogAnswer, Leaving};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardBody, CardFooter, CardHeader,
    Checkbox, Elevated as _, InputGroup, Shape, TextField, elevation, tokens,
};
use gpui::{
    AppContext as _, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::collections::HashMap;

const WIDTH: f32 = 320.;
const RADIUS: f32 = tokens::RADIUS_CARD;
/// How tall the page's words may stand before they scroll.
const WORDS_HEIGHT: f32 = 192.;
/// How much of what a page says is shown, in characters.
const WORDS_SHOWN: usize = 1200;
/// How much of an app link is shown, in characters.
const LINK_SHOWN: usize = 240;
/// How much of a program's name is shown, in characters.
const PROGRAM_SHOWN: usize = 28;
/// How much of an app link's scheme is shown, in characters.
const SCHEME_SHOWN: usize = 28;

/// `words` with no more than `shown` characters: what is left out is told
/// by an ellipsis.
fn cut(words: &str, shown: usize) -> String {
    match words.char_indices().nth(shown) {
        Some((cut, _)) => format!("{}…", words[..cut].trim_end()),
        None => words.to_string(),
    }
}

/// What is put to the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// What the page says or asks through the browser, in its own words.
    Page(Dialog),
    /// The browser is closing, and the page says that what was done in it
    /// may be lost: whether it is to close all the same.
    Quitting,
    /// The page followed an app link of `scheme`: whether it is to be
    /// opened in another program, named where the system names it. The
    /// message is the link.
    AppLink {
        scheme: String,
        program: Option<String>,
    },
}

/// What a page puts to the user, as the prompt shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// Who speaks, as the user knows them. Empty for a page with no site: a
    /// file.
    pub site: String,
    pub question: Question,
    /// The page's own words, or the app link it followed.
    pub message: String,
    /// The page has asked before since it was loaded: the user may stop it
    /// from asking.
    pub again: bool,
}

impl Asked {
    /// Whether the user is asked if a page that may lose what was done in
    /// it is to close: its tab was closed, or the browser is closing.
    pub fn is_about_closing(&self) -> bool {
        matches!(
            self.question,
            Question::Quitting | Question::Page(Dialog::Leaving(Leaving::Closing))
        )
    }

    /// The scheme of the app link asked about, as `mailto`. `None` for what
    /// a page asks itself.
    pub fn app_link_scheme(&self) -> Option<&str> {
        match &self.question {
            Question::AppLink { scheme, .. } => Some(scheme),
            Question::Page(_) | Question::Quitting => None,
        }
    }

    /// The header: who speaks comes first, as it is what the words are to
    /// be weighed by.
    fn title(&self) -> String {
        let who = match self.site.as_str() {
            "" => "This page",
            site => site,
        };
        let dialog = match &self.question {
            Question::Page(dialog) => dialog,
            Question::Quitting => return "Close the browser?".to_string(),
            Question::AppLink { program, .. } => {
                return match program {
                    Some(program) => format!("Open {}?", cut(program, PROGRAM_SHOWN)),
                    None => "Open another program?".to_string(),
                };
            }
        };
        match dialog {
            Dialog::Notice => format!("{who} says"),
            Dialog::Question | Dialog::Entry { .. } => format!("{who} asks"),
            Dialog::Leaving(Leaving::Elsewhere) => "Leave this page?".to_string(),
            Dialog::Leaving(Leaving::Reloading) => "Reload this page?".to_string(),
            Dialog::Leaving(Leaving::Closing) => "Close this tab?".to_string(),
        }
    }

    /// What stands under the header: the page's words, cut where they run
    /// too long. A page is not let to say why it should not be left, so
    /// the browser says what leaving may cost. An app link is shown under
    /// who followed it, as what the other program will be given.
    fn words(&self) -> String {
        match &self.question {
            Question::Page(Dialog::Leaving(Leaving::Closing)) => {
                "Changes you made may not be saved.".to_string()
            }
            Question::Quitting => "Changes you made may not be saved.".to_string(),
            Question::Page(Dialog::Leaving(_)) => "Changes you made may not be saved.".to_string(),
            Question::AppLink { program, .. } => {
                let who = match self.site.as_str() {
                    "" => "This page",
                    site => site,
                };
                let program = match program {
                    Some(program) => cut(program, PROGRAM_SHOWN),
                    None => "another program".to_string(),
                };
                format!(
                    "{who} wants to open a link in {program}:\n{}",
                    cut(&self.message, LINK_SHOWN)
                )
            }
            Question::Page(_) => cut(self.message.trim_end(), WORDS_SHOWN),
        }
    }

    /// What the answers are called: the one that does not agree, where
    /// there is one, and the one that does.
    fn answers(&self) -> (Option<&'static str>, &'static str) {
        let dialog = match &self.question {
            Question::Page(dialog) => dialog,
            Question::Quitting => return (Some("Stay"), "Close"),
            Question::AppLink { .. } => return (Some("Cancel"), "Open"),
        };
        match dialog {
            Dialog::Notice => (None, "OK"),
            Dialog::Question | Dialog::Entry { .. } => (Some("Cancel"), "OK"),
            Dialog::Leaving(Leaving::Elsewhere) => (Some("Stay"), "Leave"),
            Dialog::Leaving(Leaving::Reloading) => (Some("Stay"), "Reload"),
            Dialog::Leaving(Leaving::Closing) => (Some("Stay"), "Close"),
        }
    }

    /// What the choice offered beside the answers says, where there is one:
    /// to stop a page that asks again, or to open every app link of one
    /// scheme without asking.
    fn choice(&self) -> Option<String> {
        match &self.question {
            Question::AppLink { scheme, .. } => {
                Some(format!("Always open {} links", cut(scheme, SCHEME_SHOWN)))
            }
            Question::Page(_) | Question::Quitting => {
                self.again.then(|| "Stop this page from asking".to_string())
            }
        }
    }

    /// What the keys can be on, in the order Tab goes through them.
    fn parts(&self) -> Vec<Part> {
        let entry =
            matches!(self.question, Question::Page(Dialog::Entry { .. })).then_some(Part::Entry);
        let choice = self.choice().map(|_| Part::Choice);
        let dismiss = self.answers().0.map(|_| Part::Dismiss);
        entry
            .into_iter()
            .chain(choice)
            .chain(dismiss)
            .chain([Part::Accept])
            .collect()
    }
}

pub enum DialogPromptEvent {
    /// The user answered, and with it took the choice offered beside the
    /// answers, or not: see [`Asked::choice`].
    Answered { answer: DialogAnswer, chosen: bool },
    /// The pointer was pressed in the prompt: the keys are for it again.
    Pressed,
    /// The keys left the prompt for something else of the shell's.
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The line the user types what the page asks for in.
    Entry,
    /// The choice offered beside the answers.
    Choice,
    Dismiss,
    Accept,
}

/// What a key does in the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    GoTo(Part),
    /// Ticks the choice offered beside the answers, or unticks it.
    Tick,
    Accept,
    Dismiss,
}

/// What `key` does while the keys are on `part`, among `parts`. `None` for
/// a key that is not the prompt's: one the line types or moves its caret
/// with.
fn act(parts: &[Part], part: Part, key: &str, shift: bool) -> Option<Act> {
    let place = parts.iter().position(|other| *other == part).unwrap_or(0);
    let step = |by: usize| Act::GoTo(parts[(place + by) % parts.len()]);
    let both = parts.contains(&Part::Dismiss);
    Some(match (key, part) {
        // Not agreeing is always at hand. Where there is nothing to agree
        // to, it reads the notice.
        ("escape", _) => Act::Dismiss,
        ("tab", _) if shift => step(parts.len() - 1),
        ("tab", _) => step(1),
        // Enter answers from wherever it is not a press of its own.
        ("enter", Part::Entry | Part::Choice) => Act::Accept,
        ("space", Part::Choice) => Act::Tick,
        ("enter" | "space", Part::Accept) => Act::Accept,
        ("enter" | "space", Part::Dismiss) => Act::Dismiss,
        // The arrows go between the answers, as in the other prompts.
        ("left" | "right" | "up" | "down", Part::Dismiss) => Act::GoTo(Part::Accept),
        ("left" | "right" | "up" | "down", Part::Accept) if both => Act::GoTo(Part::Dismiss),
        _ => return None,
    })
}

pub struct DialogPrompt {
    asked: Asked,
    /// The line to type in, for a page that asks for one.
    entry: Option<Entity<TextField>>,
    entry_focus: Option<FocusHandle>,
    /// What has the keys while they are on an answer.
    buttons: FocusHandle,
    /// What the keys are on, while `buttons` has them.
    on: Part,
    /// The user took the choice offered beside the answers.
    chosen: bool,
    /// The keys that bring the keyboard to the prompt.
    shortcut: Option<SharedString>,
}

impl EventEmitter<DialogPromptEvent> for DialogPrompt {}

impl DialogPrompt {
    /// `shortcut` names the keys that bring the keyboard to the prompt.
    /// See [`Asked::is_about_closing`].
    pub fn is_about_closing(&self) -> bool {
        self.asked.is_about_closing()
    }

    pub fn new(
        asked: Asked,
        shortcut: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let entry = match &asked.question {
            Question::Page(Dialog::Entry { suggested }) => {
                let suggested = suggested.clone();
                Some(cx.new(|cx| {
                    let mut field = TextField::new(window, cx);
                    field.set_text(suggested, cx);
                    field
                }))
            }
            _ => None,
        };
        let entry_focus = entry.as_ref().map(|entry| entry.focus_handle(cx));
        let buttons = cx.focus_handle();
        for part in entry_focus.iter().chain([&buttons]) {
            cx.on_blur(part, window, Self::blurred).detach();
        }
        Self {
            asked,
            entry,
            entry_focus,
            buttons,
            on: Part::Accept,
            chosen: false,
            shortcut,
        }
    }

    /// Brings the keys to the prompt, unless they are in it already: to the
    /// line to type in, with what the page suggests there selected, and
    /// where there is none to the answer that agrees.
    pub fn take_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.part(window).is_none() {
            let first = self.asked.parts()[0];
            self.go_to(
                if first == Part::Entry {
                    first
                } else {
                    Part::Accept
                },
                window,
                cx,
            );
        }
    }

    /// What the keys are on, while they are in the prompt.
    fn part(&self, window: &Window) -> Option<Part> {
        if self
            .entry_focus
            .as_ref()
            .is_some_and(|entry| entry.is_focused(window))
        {
            Some(Part::Entry)
        } else if self.buttons.is_focused(window) {
            Some(self.on)
        } else {
            None
        }
    }

    fn go_to(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        match (part, &self.entry) {
            (Part::Entry, Some(entry)) => {
                let focus = entry.focus_handle(cx);
                window.focus(&focus, cx);
                entry.update(cx, |entry, cx| entry.select_all(cx));
            }
            _ => {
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
            cx.emit(DialogPromptEvent::Left);
        }
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        let entered = self
            .entry
            .as_ref()
            .map(|entry| entry.read(cx).text().to_string())
            .unwrap_or_default();
        cx.emit(DialogPromptEvent::Answered {
            answer: DialogAnswer::Accept { entered },
            chosen: self.chosen,
        });
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(DialogPromptEvent::Answered {
            answer: DialogAnswer::Dismiss,
            chosen: self.chosen,
        });
    }

    fn tick(&mut self, chosen: bool, cx: &mut Context<Self>) {
        self.chosen = chosen;
        cx.notify();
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
        let Some(act) = act(&self.asked.parts(), part, keys.key.as_str(), held.shift) else {
            return;
        };
        cx.stop_propagation();
        match act {
            Act::GoTo(part) => self.go_to(part, window, cx),
            Act::Tick => self.tick(!self.chosen, cx),
            Act::Accept => self.accept(cx),
            Act::Dismiss => self.dismiss(cx),
        }
    }
}

impl Render for DialogPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let part = self.part(window);
        let header = CardHeader::new(self.asked.title());
        let words = self.asked.words();
        let (dismiss, accept) = self.asked.answers();
        let choice = self.asked.choice();

        div()
            .id("dialog-prompt")
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(DialogPromptEvent::Pressed)),
            )
            .relative()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            // A press in the prompt is not one in what is under it. The
            // page takes none while it waits: the shell sees to that.
            .occlude()
            // What has the keys while they are on an answer. It takes no
            // room, and no press.
            .child(div().track_focus(&self.buttons).absolute().size_0())
            .child(match self.shortcut.clone() {
                Some(shortcut) => header.keys(shortcut),
                None => header,
            })
            .when(
                !words.is_empty() || self.entry.is_some() || choice.is_some(),
                |prompt| {
                    prompt.child(
                        CardBody::new().child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(tokens::SPACE_3))
                                .when(!words.is_empty(), |body| {
                                    body.child(
                                        div()
                                            .id("dialog-words")
                                            .max_h(px(WORDS_HEIGHT))
                                            .overflow_y_scroll()
                                            .flex()
                                            .flex_col()
                                            // A line the page left empty keeps
                                            // its height.
                                            .children(words.lines().map(|line| {
                                                div()
                                                    .min_h(px(tokens::TEXT_SM * 1.5))
                                                    .line_height(px(tokens::TEXT_SM * 1.5))
                                                    .child(line.to_string())
                                            })),
                                    )
                                })
                                .when_some(self.entry.clone(), |body, entry| {
                                    body.child(InputGroup::new("dialog-entry", entry))
                                })
                                .when_some(choice, |body, choice| {
                                    body.child(
                                        Checkbox::new("dialog-choice", self.chosen)
                                            .label(choice)
                                            .tab_stop(false)
                                            .focused(part == Some(Part::Choice))
                                            .on_change({
                                                let prompt = cx.entity().downgrade();
                                                move |chosen, _, cx| {
                                                    prompt
                                                        .update(cx, |prompt, cx| {
                                                            prompt.tick(chosen, cx)
                                                        })
                                                        .ok();
                                                }
                                            }),
                                    )
                                }),
                        ),
                    )
                },
            )
            .child(
                CardFooter::new()
                    // Every answer stands at the end, as in fndn's dialogs.
                    .child(div().flex_1())
                    .when_some(dismiss, |footer, label| {
                        footer.child(
                            Button::new("dialog-dismiss")
                                .label(label)
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .tab_stop(false)
                                .focused(part == Some(Part::Dismiss))
                                .on_click(
                                    cx.listener(|prompt, _: &ClickEvent, _, cx| prompt.dismiss(cx)),
                                ),
                        )
                    })
                    .child(
                        Button::new("dialog-accept")
                            .label(accept)
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .tab_stop(false)
                            .focused(part == Some(Part::Accept))
                            .on_click(
                                cx.listener(|prompt, _: &ClickEvent, _, cx| prompt.accept(cx)),
                            ),
                    ),
            )
            // Over the footer: its fill stops at the ring.
            .elevated(px(RADIUS), elevation(shadows.raised))
    }
}

/// How a page that asks is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// It had not asked since it was loaded.
    First,
    /// It asks again: the user is offered to stop it.
    Again,
    /// The user stopped it from asking: it is answered without them.
    Silenced,
}

/// What is remembered of the pages that ask, for the user not to be kept
/// answering one that asks without end: which have asked since they were
/// loaded, and which the user stopped. Each page is known by its tab.
#[derive(Default)]
pub struct Patience {
    /// The pages that asked, and whether they were stopped since.
    pages: HashMap<TabId, bool>,
}

impl Patience {
    /// The page of `tab` asks something.
    pub fn hear(&mut self, tab: TabId) -> Heard {
        match self.pages.get(&tab) {
            None => {
                self.pages.insert(tab, false);
                Heard::First
            }
            Some(false) => Heard::Again,
            Some(true) => Heard::Silenced,
        }
    }

    /// The user stopped the page of `tab` from asking.
    pub fn silence(&mut self, tab: TabId) {
        self.pages.insert(tab, true);
    }

    /// The tab loads a page, or is gone: what comes is heard afresh.
    pub fn forget(&mut self, tab: TabId) {
        self.pages.remove(&tab);
    }

    /// The page of `tab` goes to another window: what is remembered of it
    /// goes with it, for [`Patience::take_up`] there.
    pub fn let_go(&mut self, tab: TabId) -> Option<bool> {
        self.pages.remove(&tab)
    }

    /// The page of `tab` comes from another window, which remembered
    /// `stopped` of it.
    pub fn take_up(&mut self, tab: TabId, stopped: Option<bool>) {
        if let Some(stopped) = stopped {
            self.pages.insert(tab, stopped);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(site: &str, dialog: Dialog, message: &str) -> Asked {
        Asked {
            site: site.to_string(),
            question: Question::Page(dialog),
            message: message.to_string(),
            again: false,
        }
    }

    #[test]
    fn an_app_link_is_asked_about_in_the_browsers_words_and_shown() {
        let mut link = asked("example.org", Dialog::Notice, "mailto:someone@example.org");
        link.question = Question::AppLink {
            scheme: "mailto".to_string(),
            program: None,
        };
        assert_eq!(link.title(), "Open another program?");
        assert_eq!(link.answers(), (Some("Cancel"), "Open"));
        assert_eq!(
            link.words(),
            "example.org wants to open a link in another program:\nmailto:someone@example.org"
        );
        assert_eq!(link.parts(), [Part::Choice, Part::Dismiss, Part::Accept]);
        // A link that runs long is cut: the prompt keeps its size.
        link.site = String::new();
        link.message = format!("thing:{}", "a".repeat(LINK_SHOWN));
        let words = link.words();
        assert!(words.starts_with("This page wants to open a link in another program:\nthing:aaa"));
        assert!(words.ends_with('…'));
    }

    #[test]
    fn an_app_link_names_the_program_the_system_names() {
        let mut link = asked("example.org", Dialog::Notice, "mailto:someone@example.org");
        link.question = Question::AppLink {
            scheme: "mailto".to_string(),
            program: Some("Mail".to_string()),
        };
        assert_eq!(link.title(), "Open Mail?");
        assert_eq!(
            link.words(),
            "example.org wants to open a link in Mail:\nmailto:someone@example.org"
        );
        // A name that runs long does not push the answers around.
        link.question = Question::AppLink {
            scheme: "mailto".to_string(),
            program: Some("A program with a name that goes on and on".to_string()),
        };
        assert_eq!(link.title(), "Open A program with a name that g…?");
    }

    #[test]
    fn an_app_link_offers_to_open_its_scheme_without_asking() {
        let mut link = asked("example.org", Dialog::Notice, "zoommtg://zoom.us/join");
        link.question = Question::AppLink {
            scheme: "zoommtg".to_string(),
            program: Some("Zoom".to_string()),
        };
        assert_eq!(link.choice().as_deref(), Some("Always open zoommtg links"));
        let parts = link.parts();
        assert_eq!(act(&parts, Part::Choice, "space", false), Some(Act::Tick));
        assert_eq!(act(&parts, Part::Choice, "enter", false), Some(Act::Accept));
        // A scheme that runs long does not push the answers around.
        link.question = Question::AppLink {
            scheme: "a".repeat(SCHEME_SHOWN + 10),
            program: None,
        };
        let choice = link.choice().expect("a choice offered");
        assert!(choice.ends_with("… links"), "{choice}");
        // The page's own questions offer nothing until they come again.
        assert_eq!(
            asked("example.org", Dialog::Question, "Sure?").choice(),
            None
        );
    }

    #[test]
    fn a_page_that_asks_again_can_be_stopped_until_it_loads_anew() {
        let mut session = browser_core::Session::default();
        let tab = session.open("https://example.org/", browser_core::Placement::End, true);
        let other = session.open("https://example.com/", browser_core::Placement::End, true);
        let mut patience = Patience::default();
        assert_eq!(patience.hear(tab), Heard::First);
        assert_eq!(patience.hear(tab), Heard::Again);
        assert_eq!(patience.hear(tab), Heard::Again);
        patience.silence(tab);
        assert_eq!(patience.hear(tab), Heard::Silenced);
        // Another page is heard for itself.
        assert_eq!(patience.hear(other), Heard::First);
        patience.forget(tab);
        assert_eq!(patience.hear(tab), Heard::First);
    }

    #[test]
    fn the_choice_to_stop_a_page_stands_before_the_answers() {
        let mut again = asked("example.org", entry(), "Name?");
        again.again = true;
        let parts = again.parts();
        assert_eq!(
            parts,
            [Part::Entry, Part::Choice, Part::Dismiss, Part::Accept]
        );
        assert_eq!(
            again.choice().as_deref(),
            Some("Stop this page from asking")
        );
        assert_eq!(act(&parts, Part::Choice, "space", false), Some(Act::Tick));
        assert_eq!(act(&parts, Part::Choice, "enter", false), Some(Act::Accept));
        assert_eq!(
            act(&parts, Part::Choice, "tab", false),
            Some(Act::GoTo(Part::Dismiss))
        );
        let mut notice = asked("example.org", Dialog::Notice, "Hi");
        notice.again = true;
        assert_eq!(notice.parts(), [Part::Choice, Part::Accept]);
    }

    fn entry() -> Dialog {
        Dialog::Entry {
            suggested: String::new(),
        }
    }

    #[test]
    fn who_speaks_is_named_first() {
        assert_eq!(
            asked("example.org", Dialog::Notice, "Hi").title(),
            "example.org says"
        );
        assert_eq!(
            asked("example.org", Dialog::Question, "Sure?").title(),
            "example.org asks"
        );
        assert_eq!(
            asked("example.org", entry(), "Name?").title(),
            "example.org asks"
        );
        assert_eq!(asked("", Dialog::Notice, "Hi").title(), "This page says");
    }

    #[test]
    fn leaving_is_asked_in_the_browser_s_words() {
        let leaving = asked("example.org", Dialog::Leaving(Leaving::Elsewhere), "");
        assert_eq!(leaving.title(), "Leave this page?");
        assert_eq!(leaving.words(), "Changes you made may not be saved.");
        assert_eq!(leaving.answers(), (Some("Stay"), "Leave"));
        let reloading = asked("example.org", Dialog::Leaving(Leaving::Reloading), "");
        assert_eq!(reloading.title(), "Reload this page?");
        assert_eq!(reloading.answers(), (Some("Stay"), "Reload"));
        let closing = asked("example.org", Dialog::Leaving(Leaving::Closing), "");
        assert_eq!(closing.title(), "Close this tab?");
        assert_eq!(closing.answers(), (Some("Stay"), "Close"));
        assert_eq!(closing.words(), "Changes you made may not be saved.");
        assert!(closing.is_about_closing() && !reloading.is_about_closing());
    }

    #[test]
    fn a_page_that_keeps_the_browser_from_closing_says_so() {
        let mut quitting = asked("example.org", Dialog::Leaving(Leaving::Closing), "");
        quitting.question = Question::Quitting;
        assert_eq!(quitting.title(), "Close the browser?");
        assert_eq!(quitting.words(), "Changes you made may not be saved.");
        assert_eq!(quitting.answers(), (Some("Stay"), "Close"));
        assert!(quitting.is_about_closing());
    }

    #[test]
    fn words_that_run_too_long_are_cut() {
        let long = "é".repeat(WORDS_SHOWN + 50);
        let shown = asked("example.org", Dialog::Notice, &long).words();
        assert_eq!(shown.chars().count(), WORDS_SHOWN + 1);
        assert!(shown.ends_with('…'));
        assert_eq!(
            asked("example.org", Dialog::Notice, "Short\n").words(),
            "Short"
        );
    }

    #[test]
    fn a_notice_has_one_answer_and_every_key_reads_it() {
        let notice = asked("example.org", Dialog::Notice, "Hi");
        assert_eq!(notice.answers(), (None, "OK"));
        let parts = notice.parts();
        assert_eq!(act(&parts, Part::Accept, "enter", false), Some(Act::Accept));
        assert_eq!(
            act(&parts, Part::Accept, "escape", false),
            Some(Act::Dismiss)
        );
        // Nowhere else to go.
        assert_eq!(
            act(&parts, Part::Accept, "tab", false),
            Some(Act::GoTo(Part::Accept))
        );
        assert_eq!(act(&parts, Part::Accept, "left", false), None);
    }

    #[test]
    fn the_keys_go_through_what_a_question_has() {
        let parts = asked("example.org", entry(), "Name?").parts();
        assert_eq!(
            act(&parts, Part::Entry, "tab", false),
            Some(Act::GoTo(Part::Dismiss))
        );
        assert_eq!(
            act(&parts, Part::Dismiss, "tab", false),
            Some(Act::GoTo(Part::Accept))
        );
        assert_eq!(
            act(&parts, Part::Accept, "tab", false),
            Some(Act::GoTo(Part::Entry))
        );
        assert_eq!(
            act(&parts, Part::Entry, "tab", true),
            Some(Act::GoTo(Part::Accept))
        );
        assert_eq!(act(&parts, Part::Entry, "enter", false), Some(Act::Accept));
        assert_eq!(
            act(&parts, Part::Dismiss, "space", false),
            Some(Act::Dismiss)
        );
        assert_eq!(
            act(&parts, Part::Accept, "left", false),
            Some(Act::GoTo(Part::Dismiss))
        );
        // What the line types with is left to it.
        assert_eq!(act(&parts, Part::Entry, "space", false), None);
        assert_eq!(act(&parts, Part::Entry, "left", false), None);
    }
}
