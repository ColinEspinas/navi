//! Importing from another browser: its spaces and pinned tabs, its
//! bookmarks, its history and its addresses, never its passwords, cards or
//! cookies. Passwords come from a file the user exports, on the Passwords
//! page.
//!
//! The dialog lists the profiles of the browsers found on this computer,
//! and what each has to bring. What is chosen is read away from the
//! window, from copies of the browser's files: the browser may be running.
//! It is then added to the window's session, and the history to the one
//! all windows share, and the user is told what came.
//!
//! Spaces come as new spaces of the window. Bookmarks come into the space
//! shown, a folder of pinned tabs for each place the browser kept them.
//!
//! `BROWSER_IMPORT_FROM` names a folder to look for the browsers in, in
//! place of the system's own: on Windows its `Local` and `Roaming` stand
//! for `%LOCALAPPDATA%` and `%APPDATA%`, on macOS it stands for
//! `~/Library/Application Support`.

use super::Shell;
use crate::system;
use browser_core::import::{self, Bring, Profile, Roots};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Checkbox, Dialog, Field, Select, Shape,
    tokens,
};
use gpui::{
    App, Context, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};
use std::path::PathBuf;

/// The variable that names a folder to look for the browsers in.
const IMPORT_FROM: &str = "BROWSER_IMPORT_FROM";

/// The import dialog, and what it was given to choose from.
pub(super) struct Importing {
    open: bool,
    /// The profiles found when it opened.
    profiles: Vec<Profile>,
    /// The one chosen, among them.
    chosen: usize,
    /// What the user wants brought, of what the chosen one has.
    bring: Bring,
    /// What is chosen is being read.
    working: bool,
}

impl Importing {
    pub(super) fn new(_window: &mut Window, _cx: &mut Context<Shell>) -> Self {
        Self {
            open: false,
            profiles: Vec::new(),
            chosen: 0,
            bring: Bring::default(),
            working: false,
        }
    }

    /// Whether the dialog is up: it has the keys, and the pages have no
    /// pointer.
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    /// The dialog takes the keys itself as it opens.
    pub(super) fn take_keys(&self, _window: &mut Window, _cx: &mut App) {}

    fn chosen(&self) -> Option<&Profile> {
        self.profiles.get(self.chosen)
    }

    /// Chooses the profile at `at`, and all it has to bring.
    fn choose(&mut self, at: usize) {
        self.chosen = at;
        self.bring = self.chosen().map(Profile::offers).unwrap_or_default();
    }
}

/// Where the browsers keep their data on this computer, or in the folder
/// [`IMPORT_FROM`] names.
pub(super) fn roots() -> Option<Roots> {
    if let Some(folder) = std::env::var_os(IMPORT_FROM).filter(|folder| !folder.is_empty()) {
        let folder = PathBuf::from(folder);
        return Some(if cfg!(target_os = "macos") {
            Roots::Mac { support: folder }
        } else {
            Roots::Windows {
                local: folder.join("Local"),
                roaming: folder.join("Roaming"),
            }
        });
    }
    if cfg!(target_os = "macos") {
        Some(Roots::Mac {
            support: dirs::data_dir()?,
        })
    } else if cfg!(windows) {
        Some(Roots::Windows {
            local: dirs::data_local_dir()?,
            roaming: dirs::data_dir()?,
        })
    } else {
        None
    }
}

impl Shell {
    /// Opens the import dialog, on the browsers found now.
    pub(super) fn open_import(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.bar = None;
        if self.importing.working {
            self.importing.open = true;
            return;
        }
        let profiles = roots()
            .map(|roots| import::detect(&roots))
            .unwrap_or_default();
        // A profile with nothing to bring is no choice.
        self.importing.profiles = profiles
            .into_iter()
            .filter(|profile| profile.offers().any())
            .collect();
        self.importing.choose(0);
        self.importing.open = true;
    }

    fn close_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.importing.open = false;
        self.settle(window, cx);
    }

    /// Reads what is chosen away from the window, then adds it.
    fn start_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.importing.chosen().cloned() else {
            return;
        };
        let bring = self.importing.bring;
        if self.importing.working || !bring.any() {
            return;
        }
        self.importing.working = true;
        let read = cx
            .background_executor()
            .spawn(async move { import::read(&profile, bring) });
        cx.spawn_in(window, async move |shell, cx| {
            let read = read.await;
            shell
                .update_in(cx, |shell, window, cx| shell.imported(read, window, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// What was read came back: it is added, and the user is told.
    fn imported(
        &mut self,
        read: anyhow::Result<import::Imported>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.importing.working = false;
        self.importing.open = false;
        let told = match read {
            Ok(mut imported) => {
                let addresses = std::mem::take(&mut imported.addresses);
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
                counts.told()
            }
            Err(error) => {
                log::warn!("importing failed: {error:#}");
                "Couldn't import from this browser".to_string()
            }
        };
        if let Some(tab) = self.session.in_view_id() {
            self.tell(tab, told, cx);
        }
        self.settle(window, cx);
    }

    /// The import dialog, drawn over everything while it is up and while it
    /// fades.
    pub(super) fn import_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let importing = &self.importing;
        let shell = cx.weak_entity();
        let with_shell = move |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell.update(cx, |shell, cx| act(shell, window, cx)).ok();
            }
        };
        let close = with_shell(Shell::close_import);
        let start = with_shell(Shell::start_import);
        let dialog = Dialog::new("import-from-browser", importing.open)
            .title("Import from another browser")
            .description("To bring passwords, export them there and import the file in Passwords.")
            .on_dismiss(close.clone());
        let Some(profile) = importing.chosen() else {
            return dialog
                .child(
                    div()
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.ink_2)
                        .child("No other browser found on this computer."),
                )
                .action(
                    Button::new("import-close")
                        .label("Close")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| close(window, cx)),
                );
        };

        let shell = cx.weak_entity();
        let browsers = importing
            .profiles
            .iter()
            .fold(
                Select::new("import-profile", importing.chosen, px(0.)).fill(),
                |select, profile| select.option(profile.label()),
            )
            .on_change({
                let shell = shell.clone();
                move |at, _, cx| {
                    shell
                        .update(cx, |shell, cx| {
                            shell.importing.choose(at);
                            cx.notify();
                        })
                        .ok();
                }
            });

        let offers = profile.offers();
        let bring = importing.bring;
        let tick = |id: &'static str, label: &'static str, on: bool, set: fn(&mut Bring, bool)| {
            let shell = shell.clone();
            Checkbox::new(id, on)
                .label(label)
                .disabled(importing.working)
                .on_change(move |on, _, cx| {
                    shell
                        .update(cx, |shell, cx| {
                            set(&mut shell.importing.bring, on);
                            cx.notify();
                        })
                        .ok();
                })
        };
        let mut choices = div().flex().flex_col().gap(px(tokens::SPACE_2));
        if offers.spaces {
            choices = choices.child(tick(
                "import-spaces",
                "Spaces and pinned tabs",
                bring.spaces,
                |bring, on| bring.spaces = on,
            ));
        }
        if offers.bookmarks {
            choices = choices.child(tick(
                "import-bookmarks",
                "Bookmarks, as folders of pinned tabs in this space",
                bring.bookmarks,
                |bring, on| bring.bookmarks = on,
            ));
        }
        if offers.history {
            choices = choices.child(tick(
                "import-history",
                "History",
                bring.history,
                |bring, on| bring.history = on,
            ));
        }
        if offers.addresses {
            choices = choices.child(tick(
                "import-addresses",
                "Addresses",
                bring.addresses,
                |bring, on| bring.addresses = on,
            ));
        }

        let label: SharedString = if importing.working {
            "Importing…".into()
        } else {
            "Import".into()
        };
        let can = bring.and(offers).any() && !importing.working;
        dialog
            .on_submit({
                let start = start.clone();
                move |window, cx| {
                    if can {
                        start(window, cx)
                    }
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_4))
                    .child(Field::new("import-profile-field", "Browser", browsers))
                    .child(choices),
            )
            .action(
                Button::new("import-cancel")
                    .label("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
            .action(
                Button::new("import-start")
                    .label(label)
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .disabled(!can)
                    .on_click(move |_, window, cx| start(window, cx)),
            )
    }
}
