//! The welcome a new profile opens on (see [`crate::welcome_page`]), as the
//! window keeps it: which step is shown, the browsers found to import
//! from and what came of each, whether the system was asked to make this
//! its browser, and the spaces that came, which the welcome lands on.
//!
//! It is shown once, on a profile the browser made at this start: the main
//! window opens on it, as a tab of the space shown. "Show welcome" shows
//! it again, from its first step.

use super::{IntentHandler, Shell, importing};
use crate::{
    browser::Browser,
    profile::Profile as BrowserProfile,
    system,
    welcome_page::{Brought, DefaultAsked, Found, Step, WelcomeAsk, WelcomePage},
};
use browser_core::{BuiltIn, Command, Placement, Session, SpaceId, import};
use gpui::{AnyElement, Context, IntoElement as _, SharedString, Window};

/// The welcome, as this window keeps it.
pub(super) struct Welcoming {
    /// The steps with a marker, in order.
    steps: Vec<Step>,
    step: Step,
    /// How many times a step was entered.
    entered: u64,
    /// The profiles of other browsers found, with what each has to bring,
    /// nothing among it, and what came of it.
    found: Vec<(import::Profile, import::Bring, Brought)>,
    /// The welcome opened on a profile this start made: what the user had
    /// before it is only the tab of the welcome.
    first_run: bool,
    /// The system was asked to make this its browser.
    asked_default: bool,
    /// The spaces the imports added, in order.
    spaces: Vec<SpaceId>,
    /// An import put bookmarks into the space the welcome is in.
    bookmarks: bool,
}

/// Opens the welcome in `session`, the window in front's, when `profile` was
/// made by this start. Says whether it did.
pub(super) fn greet(session: &mut Session, profile: &BrowserProfile) -> bool {
    if !profile.take_welcome() {
        return false;
    }
    session.open(BuiltIn::Welcome.url(), Placement::End, true);
    true
}

impl Welcoming {
    /// The welcome of a window whose session is `session`: ready to show
    /// when a tab of it is on the welcome, `first_run` when the window
    /// opened it for a new profile.
    pub(super) fn new(session: &Session, first_run: bool, default: Option<bool>) -> Self {
        let mut welcoming = Self {
            steps: Vec::new(),
            step: Step::Import,
            entered: 0,
            found: Vec::new(),
            first_run,
            asked_default: false,
            spaces: Vec::new(),
            bookmarks: false,
        };
        if session
            .all_tabs()
            .any(|tab| tab.built_in() == Some(BuiltIn::Welcome))
        {
            welcoming.start(default);
        }
        welcoming
    }

    /// Back to the first step, on the browsers found now. The default
    /// browser is asked about when the system can tell, and it is not this
    /// one yet.
    fn start(&mut self, default: Option<bool>) {
        self.found = importing::roots()
            .map(|roots| import::detect(&roots))
            .unwrap_or_default()
            .into_iter()
            .map(|profile| {
                let offers = profile.offers();
                (profile, offers, Brought::Not)
            })
            .filter(|(_, offers, _)| offers.any())
            .collect();
        self.steps = std::iter::once(Step::Import)
            .chain((default == Some(false)).then_some(Step::Default))
            .chain(std::iter::once(Step::Layout))
            .collect();
        self.step = Step::Import;
        self.asked_default = false;
    }

    /// Shows `step`, its entrance with it.
    fn go_to(&mut self, step: Step) {
        if step != self.step {
            self.step = step;
            self.entered += 1;
        }
    }

    /// The step after the one shown, or before it.
    fn beside(&self, later: bool) -> Step {
        let at = self.steps.iter().position(|step| *step == self.step);
        match (at, later) {
            (Some(at), true) => self.steps.get(at + 1).copied().unwrap_or(Step::Done),
            (Some(at), false) => self.steps[at.saturating_sub(1)],
            // From the last step, back is the one before it.
            (None, false) => self.steps.last().copied().unwrap_or(Step::Import),
            (None, true) => Step::Done,
        }
    }
}

impl Shell {
    /// Shows the welcome again, from its first step.
    pub(super) fn show_welcome(&mut self, cx: &mut Context<Self>) {
        if self.tab_on(BuiltIn::Welcome).is_none() {
            let default = self.browser.read(cx).is_default_browser();
            self.welcoming.start(default);
            self.welcoming.first_run = false;
        }
        self.show(BuiltIn::Welcome);
    }

    pub(super) fn welcome_asked(
        &mut self,
        ask: WelcomeAsk,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ask {
            WelcomeAsk::Import(at) => self.welcome_import(at, window, cx),
            WelcomeAsk::Next => {
                let next = self.welcoming.beside(true);
                self.welcoming.go_to(next);
            }
            WelcomeAsk::Back => {
                let back = self.welcoming.beside(false);
                self.welcoming.go_to(back);
            }
            WelcomeAsk::MakeDefault => {
                self.welcoming.asked_default = true;
                self.browser.read(cx).make_default_browser();
            }
            WelcomeAsk::Finish => self.finish_welcome(),
        }
    }

    /// Reads all the browser found at `at` has, away from the window, then
    /// adds it: its spaces as new spaces, its bookmarks to the space shown.
    fn welcome_import(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let busy = self
            .welcoming
            .found
            .iter()
            .any(|(_, _, brought)| *brought == Brought::Working);
        let Some((profile, offers, brought)) = self.welcoming.found.get_mut(at) else {
            return;
        };
        if busy || matches!(brought, Brought::Came(_)) {
            return;
        }
        *brought = Brought::Working;
        let (profile, offers) = (profile.clone(), *offers);
        let read = cx
            .background_executor()
            .spawn(async move { import::read(&profile, offers) });
        cx.spawn_in(window, async move |shell, cx| {
            let read = read.await;
            shell
                .update_in(cx, |shell, window, cx| {
                    shell.welcome_imported(at, read, window, cx)
                })
                .ok();
        })
        .detach();
    }

    fn welcome_imported(
        &mut self,
        at: usize,
        read: anyhow::Result<import::Imported>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let brought = match read {
            Ok(mut imported) => {
                let addresses = std::mem::take(&mut imported.addresses);
                let bookmarks = !imported.bookmarks.is_empty();
                let before: Vec<SpaceId> = self.session.spaces().iter().map(|s| s.id()).collect();
                let into = self.session.shown_space_id();
                let browser = self.browser.clone();
                let session = &mut self.session;
                let counts = browser.update(cx, |browser, cx| {
                    browser.change_history(
                        |history| import::take_in(imported, session, into, history, system::now()),
                        cx,
                    )
                });
                let autofill = browser.read(cx).autofill().clone();
                let counts = import::Counts {
                    addresses: autofill
                        .update(cx, |autofill, cx| autofill.take_in_addresses(addresses, cx)),
                    ..counts
                };
                self.welcoming.spaces.extend(
                    self.session
                        .spaces()
                        .iter()
                        .map(|space| space.id())
                        .filter(|id| !before.contains(id)),
                );
                self.welcoming.bookmarks |= bookmarks && counts.tabs > 0;
                Brought::Came(counts)
            }
            Err(error) => {
                log::warn!("importing failed: {error:#}");
                Brought::Failed
            }
        };
        if let Some((_, _, was)) = self.welcoming.found.get_mut(at) {
            *was = brought;
        }
        self.settle(window, cx);
    }

    /// Leaves the welcome for a new tab: in the first space brought, when
    /// spaces came, or where the welcome was. On a new profile the space
    /// the welcome was in goes, when it held nothing else: the user's
    /// spaces are the ones they brought.
    fn finish_welcome(&mut self) {
        let Some(tab) = self.tab_on(BuiltIn::Welcome) else {
            return;
        };
        let first = self
            .welcoming
            .spaces
            .iter()
            .copied()
            .find(|space| self.session.space(*space).is_some());
        let Some(first) = first else {
            self.session.navigate(tab, BuiltIn::NewTab.url());
            return;
        };
        let start = self.session.space_of(tab);
        let only_the_welcome = start
            .and_then(|start| self.session.space(start))
            .is_some_and(|space| space.tabs().iter().all(|other| other.id() == tab));
        self.session.show_space(first);
        self.session
            .open(BuiltIn::NewTab.url(), Placement::End, true);
        match start {
            Some(start)
                if self.welcoming.first_run && only_the_welcome && !self.welcoming.bookmarks =>
            {
                self.session.delete_space(start);
            }
            _ => self.close_tab(tab),
        }
    }

    /// The welcome, as it stands.
    pub(super) fn welcome_page(&self, shared: &Browser, on_intent: IntentHandler) -> AnyElement {
        let welcoming = &self.welcoming;
        let keymap = shared.keymap();
        let keys = [
            (Command::EditAddress, "Command bar"),
            (Command::NewTab, "New tab"),
        ]
        .into_iter()
        .filter_map(|(command, what)| {
            let chord = keymap.chord_for(command)?;
            Some((SharedString::from(chord.to_string()), what))
        })
        .collect();
        let steps = if welcoming.steps.is_empty() {
            vec![Step::Import, Step::Layout]
        } else {
            welcoming.steps.clone()
        };
        WelcomePage::new(
            steps,
            welcoming.step,
            welcoming.entered,
            welcoming
                .found
                .iter()
                .map(|(profile, offers, brought)| Found {
                    label: profile.label(),
                    offers: *offers,
                    brought: *brought,
                })
                .collect(),
            DefaultAsked {
                is_default: shared.is_default_browser(),
                asked: welcoming.asked_default,
            },
            welcoming
                .spaces
                .iter()
                .filter(|space| self.session.space(**space).is_some())
                .count(),
            shared.settings(),
            shared.mods().mods(),
            keys,
            on_intent,
        )
        .into_any_element()
    }
}
