//! Clearing browsing data, and forgetting a site: the dialogs that ask
//! what, and the notice that says it is done.
//!
//! The clearing dialog asks how far back, which storages in a window with
//! separate spaces, and what: the history, cookies and site data, the
//! cache, the downloads list, the permissions. It stays up, saying it is
//! clearing, until the engine is done, then tells so over the page. The
//! browser clears; the window only asks (see `browser::clearing`).
//!
//! Forgetting a site is asked first too, as it cannot be undone: its
//! history, its cookies and site data in every storage, its permissions.

use super::Shell;
use browser_core::TabId;
use browser_core::{
    StorageId, address,
    clearing::{self, Choice, ScopeChoice, Span},
};
use engine::ClearingId;
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Checkbox, Dialog, Field,
    Select, Shape, tokens,
};
use gpui::{
    AnyElement, App, Context, IntoElement, ParentElement as _, SharedString, Styled as _,
    WeakEntity, Window, div, px,
};

/// The clearing dialog, and what the user chose in it.
pub(super) struct Clearing {
    open: bool,
    choice: Choice,
    span: Span,
    /// The scopes offered when it opened, and the place of the one chosen.
    scopes: Vec<ScopeChoice>,
    scope: usize,
    /// The clearing the engine works on, while the dialog waits for it.
    working: Option<ClearingId>,
    /// The site the user is asked whether to forget, while the question is
    /// up, and the one last asked about, which the question shows as it
    /// fades.
    forgetting: Option<String>,
    forgot_last: String,
    /// The forgetting the engine works on, with the site's name.
    forgetting_site: Option<(ClearingId, String)>,
    /// The clearing of a site's data the engine works on, with the tab it
    /// was asked from, to load again once it is done.
    clearing_site: Option<(ClearingId, TabId)>,
}

impl Clearing {
    pub(super) fn new() -> Self {
        Self {
            open: false,
            choice: Choice::default(),
            span: Span::default(),
            scopes: Vec::new(),
            scope: 0,
            working: None,
            forgetting: None,
            forgot_last: String::new(),
            forgetting_site: None,
            clearing_site: None,
        }
    }

    /// Whether a dialog of it is up: it has the keys, and the pages have no
    /// pointer.
    pub(super) fn is_open(&self) -> bool {
        self.open || self.forgetting.is_some()
    }
}

impl Shell {
    /// The storages of this window's separate spaces.
    fn separate_storages(&self) -> Vec<StorageId> {
        self.session
            .spaces()
            .iter()
            .filter_map(|space| space.storage())
            .collect()
    }

    /// Opens the clearing dialog, on the spaces of the window as they are.
    pub(super) fn open_clearing(&mut self) {
        self.bar = None;
        if self.clearing.working.is_none() {
            let scopes = clearing::scopes(
                self.session
                    .spaces()
                    .iter()
                    .map(|space| (space.name(), space.storage())),
            );
            self.clearing.scope = 0;
            self.clearing.scopes = scopes;
        }
        self.clearing.open = true;
    }

    fn close_clearing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Once the engine works on it, it is done whether the dialog is up
        // or not: the notice says when.
        self.clearing.open = false;
        self.settle(window, cx);
    }

    /// Clears what was chosen.
    fn start_clearing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let clearing = &self.clearing;
        if clearing.working.is_some() || !clearing.choice.any() {
            return;
        }
        let (choice, span) = (clearing.choice, clearing.span);
        let scope = clearing
            .scopes
            .get(clearing.scope)
            .map(|chosen| chosen.scope)
            .unwrap_or_default();
        let separate = self.separate_storages();
        let working = self.browser.update(cx, |browser, cx| {
            browser.clear_browsing_data(choice, span, scope, &separate, cx)
        });
        match working {
            Some(id) => {
                self.clearing.working = Some(id);
                cx.notify();
            }
            None => self.cleared(cx),
        }
        self.settle(window, cx);
    }

    /// The engine is done with the clearing `id`: if it is this window's,
    /// the dialog closes and the user is told.
    pub(super) fn clearing_done(&mut self, id: ClearingId, cx: &mut Context<Self>) {
        if self.clearing.working == Some(id) {
            self.clearing.working = None;
            self.cleared(cx);
        } else if let Some((_, site)) = self
            .clearing
            .forgetting_site
            .take_if(|(working, _)| *working == id)
        {
            if let Some(tab) = self.session.in_view_id() {
                self.tell(tab, format!("{site} forgotten"), cx);
            }
            cx.notify();
        } else if let Some((_, tab)) = self
            .clearing
            .clearing_site
            .take_if(|(working, _)| *working == id)
        {
            // Loaded again, the page has nothing of what it stored.
            self.pages.reload(tab, false);
            self.tell(tab, "Site data cleared", cx);
        }
    }

    /// Clears what the site of the page in view stored, in every storage:
    /// the page loads again once it is done.
    pub(super) fn clear_site_data_in_view(&mut self, cx: &mut Context<Self>) {
        let in_view = self.session.in_view().filter(|tab| tab.has_page());
        let Some((tab, url)) = in_view.map(|tab| (tab.id(), tab.url().to_string())) else {
            return;
        };
        let separate = self.separate_storages();
        let working = self
            .browser
            .read(cx)
            .clear_site_data(address::site_of(&url), &separate);
        if let Some(id) = working {
            self.clearing.clearing_site = Some((id, tab));
        }
    }

    /// What was chosen is cleared: the dialog closes, and the user is told.
    /// The keys go back to where they were as the window is drawn.
    fn cleared(&mut self, cx: &mut Context<Self>) {
        self.clearing.open = false;
        if let Some(tab) = self.session.in_view_id() {
            self.tell(tab, "Browsing data cleared", cx);
        }
        cx.notify();
    }

    /// Asks the user whether to forget `site`.
    pub(super) fn ask_to_forget_site(&mut self, site: String) {
        self.bar = None;
        self.site_panel = None;
        if !site.is_empty() {
            self.clearing.forgot_last.clone_from(&site);
            self.clearing.forgetting = Some(site);
        }
    }

    /// Asks the user whether to forget the site of the page in view: none
    /// for a page that is not of the web.
    pub(super) fn ask_to_forget_site_in_view(&mut self) {
        let site = self
            .session
            .in_view()
            .and_then(|tab| clearing::origin_of(tab.url()).map(|_| tab.url().to_string()))
            .map(|url| address::site_of(&url).to_string());
        match site {
            Some(site) => self.ask_to_forget_site(site),
            None => {
                self.bar = None;
                self.site_panel = None;
            }
        }
    }

    /// The user answered whether to forget the site asked about.
    fn answered_forget_site(&mut self, forget: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.clearing.forgetting.take() else {
            return;
        };
        if forget {
            let separate = self.separate_storages();
            let working = self
                .browser
                .update(cx, |browser, cx| browser.forget_site(&site, &separate, cx));
            if let Some(id) = working {
                self.clearing.forgetting_site = Some((id, site));
            }
        }
        self.settle(window, cx);
    }

    /// The dialogs of clearing, drawn over everything while one is up and
    /// while it fades.
    pub(super) fn clearing_dialogs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(self.clearing_dialog(cx))
            .child(self.forget_site_dialog(cx))
    }

    fn forget_site_dialog(&self, cx: &mut Context<Self>) -> AlertDialog {
        let shell = cx.weak_entity();
        let answer = move |forget: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        shell.answered_forget_site(forget, window, cx)
                    })
                    .ok();
            }
        };
        AlertDialog::new("forget-site", self.clearing.forgetting.is_some())
            .title(format!("Forget {}?", self.clearing.forgot_last))
            .description(
                "Deletes its history, cookies, site data, permissions and settings in every \
                 space. You'll be signed out of it.",
            )
            .action("Forget site")
            .danger()
            .on_cancel(answer(false))
            .on_action(answer(true))
    }

    fn clearing_dialog(&self, cx: &mut Context<Self>) -> Dialog {
        let colors = cx.theme().colors();
        let clearing = &self.clearing;
        let shell = cx.weak_entity();
        let with_shell = move |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell.update(cx, |shell, cx| act(shell, window, cx)).ok();
            }
        };
        let close = with_shell(Shell::close_clearing);
        let start = with_shell(Shell::start_clearing);
        let shell = cx.weak_entity();
        let working = clearing.working.is_some();

        let spans = Span::ALL
            .iter()
            .fold(
                Select::new(
                    "clear-span",
                    Span::ALL
                        .iter()
                        .position(|span| *span == clearing.span)
                        .unwrap_or(0),
                    px(0.),
                )
                .fill(),
                |select, span| select.option(span.label()),
            )
            .on_change(change(&shell, |clearing, at| clearing.span = Span::ALL[at]));
        let mut settings = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            .child(Field::new("clear-span-field", "Time range", spans));
        if !clearing.scopes.is_empty() {
            let scopes = clearing
                .scopes
                .iter()
                .fold(
                    Select::new("clear-scope", clearing.scope, px(0.)).fill(),
                    |select, scope| select.option(scope.label.clone()),
                )
                .on_change(change(&shell, |clearing, at| clearing.scope = at));
            let mut field = Field::new("clear-scope-field", "In", scopes);
            if clearing.scope > 0 {
                field =
                    field.helper("History, downloads and permissions are the same in every space.");
            }
            settings = settings.child(field);
        }

        let choice = clearing.choice;
        let tick = |id: &'static str,
                    label: &'static str,
                    hint: &'static str,
                    on: bool,
                    set: fn(&mut Choice, bool)|
         -> AnyElement {
            let shell = shell.clone();
            div()
                .flex()
                .flex_col()
                .child(
                    Checkbox::new(id, on)
                        .label(label)
                        .disabled(working)
                        .on_change(move |on, _, cx| {
                            shell
                                .update(cx, |shell, cx| {
                                    set(&mut shell.clearing.choice, on);
                                    cx.notify();
                                })
                                .ok();
                        }),
                )
                // Under the label, past the box and its gap.
                .child(
                    div()
                        .pl(px(16. + tokens::SPACE_2))
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_2)
                        .child(hint),
                )
                .into_any_element()
        };
        let choices = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .child(tick(
                "clear-history",
                "History",
                "Pages visited, archived tabs and address suggestions",
                choice.history,
                |choice, on| choice.history = on,
            ))
            .child(tick(
                "clear-cookies",
                "Cookies and site data",
                "Signs you out of most sites",
                choice.cookies,
                |choice, on| choice.cookies = on,
            ))
            .child(tick(
                "clear-cache",
                "Cached images and files",
                "All of it, whatever the time range",
                choice.cache,
                |choice, on| choice.cache = on,
            ))
            .child(tick(
                "clear-downloads",
                "Downloads list",
                "The files stay on your computer",
                choice.downloads,
                |choice, on| choice.downloads = on,
            ))
            .child(tick(
                "clear-permissions",
                "Site permissions",
                "Sites ask again for the camera, location and the rest",
                choice.permissions,
                |choice, on| choice.permissions = on,
            ));

        let label: SharedString = if working {
            "Clearing…".into()
        } else {
            "Clear data".into()
        };
        let can = choice.any() && !working;
        Dialog::new("clear-browsing-data", clearing.open)
            .title("Clear browsing data")
            .on_dismiss(close.clone())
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
                    .child(settings)
                    .child(choices),
            )
            .action(
                Button::new("clear-cancel")
                    .label(if working { "Close" } else { "Cancel" })
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
            .action(
                Button::new("clear-start")
                    .label(label)
                    .variant(ButtonVariant::Danger)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .disabled(!can)
                    .on_click(move |_, window, cx| start(window, cx)),
            )
    }
}

/// What a select of the dialog does: changes what was chosen, by the place
/// of the option.
fn change(
    shell: &WeakEntity<Shell>,
    set: fn(&mut Clearing, usize),
) -> impl Fn(usize, &mut Window, &mut App) + 'static {
    let shell = shell.clone();
    move |at, _, cx| {
        shell
            .update(cx, |shell, cx| {
                set(&mut shell.clearing, at);
                cx.notify();
            })
            .ok();
    }
}
