//! The user's own search engines: the dialog that adds one or changes one,
//! opened from the settings, and taking one away.

use super::{NoticeDoes, Shell, WINDOW_NOTICE_TIME};
use browser_core::{
    address::{EngineEntry, EnginePart},
    image_search::ImageSearch,
};
use fndn::{
    Button, ButtonSize, ButtonVariant, Dialog, Field, InputGroup, Shape, TextField, TextFieldEvent,
    tokens,
};
use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, Window, div, px,
};

/// How wide the field of the bang is, beside the name's.
const BANG_WIDTH: f32 = 140.;

/// The dialog, and what is typed in it.
pub(super) struct EngineCard {
    open: bool,
    /// The bang of the engine being changed, or none for a new one.
    editing: Option<String>,
    name: Entity<TextField>,
    bang: Entity<TextField>,
    url: Entity<TextField>,
    suggestions: Entity<TextField>,
    images: Entity<TextField>,
    /// What the engine being changed has besides, which no field shows: how
    /// it is sent an image, when its settings were written by hand.
    kept: Option<ImageSearch>,
    /// What is wrong, and with which field.
    problem: Option<(EnginePart, SharedString)>,
}

impl EngineCard {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let mut field = |placeholder: &'static str| {
            let field = cx.new(|cx| TextField::new(window, cx).placeholder(placeholder));
            // What was wrong is being put right.
            cx.subscribe(&field, |shell: &mut Shell, _, event, cx| match event {
                TextFieldEvent::Changed => {
                    shell.engine_card.problem = None;
                    cx.notify();
                }
            })
            .detach();
            field
        };
        Self {
            open: false,
            editing: None,
            name: field("Kagi"),
            bang: field("k"),
            url: field("https://kagi.com/search?q=%s"),
            suggestions: field("Optional"),
            images: field("Optional"),
            kept: None,
            problem: None,
        }
    }

    /// Whether the dialog is up: it has the keys, and the pages have no
    /// pointer.
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    fn fields(&self) -> [&Entity<TextField>; 5] {
        [
            &self.name,
            &self.bang,
            &self.url,
            &self.suggestions,
            &self.images,
        ]
    }

    /// The dialog takes the keys itself as it opens; given them again, its
    /// fields keep them.
    pub(super) fn take_keys(&self, window: &mut Window, cx: &mut App) {
        if self.open
            && !self
                .fields()
                .iter()
                .any(|field| field.focus_handle(cx).is_focused(window))
        {
            window.focus(&self.name.focus_handle(cx), cx);
        }
    }
}

impl Shell {
    /// Opens the dialog on the engine of the user's with this bang, or for a
    /// new one.
    pub(super) fn open_engine_card(&mut self, bang: Option<String>, cx: &mut Context<Self>) {
        let entry = bang.as_ref().and_then(|bang| {
            let settings = self.browser.read(cx).settings();
            let mut entries = settings.engine_entries().iter();
            entries.find(|entry| entry.bang == *bang).cloned()
        });
        let card = &mut self.engine_card;
        card.open = true;
        card.problem = None;
        card.editing = entry.as_ref().map(|entry| entry.bang.clone());
        let entry = entry.unwrap_or_else(|| EngineEntry {
            name: String::new(),
            bang: String::new(),
            url: String::new(),
            suggestions: None,
            images: None,
        });
        let by_address = entry
            .images
            .as_ref()
            .and_then(|images| images.address.clone());
        card.kept = entry.images;
        let texts = [
            entry.name,
            entry.bang,
            entry.url,
            entry.suggestions.unwrap_or_default(),
            by_address.unwrap_or_default(),
        ];
        for (field, text) in card.fields().into_iter().zip(texts) {
            field.update(cx, |field, cx| field.set_text(text, cx));
        }
    }

    fn close_engine_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.engine_card.open = false;
        self.settle(window, cx);
    }

    /// Adds the engine typed, or changes the one the dialog is open on; or
    /// says what is wrong with it, and gives its field the keys.
    fn submit_engine_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let card = &self.engine_card;
        if !card.open {
            return;
        }
        let text = |field: &Entity<TextField>| field.read(cx).text().to_string();
        let typed = EngineEntry {
            name: text(&card.name),
            bang: text(&card.bang),
            url: text(&card.url),
            suggestions: Some(text(&card.suggestions)),
            images: Some(ImageSearch {
                address: Some(text(&card.images)),
                ..card.kept.clone().unwrap_or_default()
            }),
        };
        let shared = self.browser.read(cx);
        match typed.typed(shared.search(), card.editing.as_deref()) {
            Ok(entry) => {
                let mut settings = shared.settings().clone();
                settings.add_engine(entry, card.editing.as_deref());
                self.change_settings(settings, cx);
                self.close_engine_card(window, cx);
            }
            Err((part, problem)) => {
                let field = match part {
                    EnginePart::Name => &card.name,
                    EnginePart::Bang => &card.bang,
                    EnginePart::Url => &card.url,
                    EnginePart::Suggestions => &card.suggestions,
                    EnginePart::Images => &card.images,
                };
                window.focus(&field.focus_handle(cx), cx);
                self.engine_card.problem = Some((part, problem.into()));
                cx.notify();
            }
        }
    }

    /// Takes away the engine of the user's with this bang, and offers to put
    /// it back for a moment.
    pub(super) fn remove_engine(&mut self, bang: &str, cx: &mut Context<Self>) {
        let mut settings = self.browser.read(cx).settings().clone();
        let mut entries = settings.engine_entries().iter();
        let Some(entry) = entries.find(|entry| entry.bang == bang).cloned() else {
            return;
        };
        let before = settings.clone();
        settings.remove_engine(bang);
        self.change_settings(settings, cx);
        let undo = NoticeDoes::PutEngineBack {
            entry: Box::new(entry.clone()),
            searched: before.search().eq_ignore_ascii_case(bang),
            for_images: before.image_search() == Some(bang),
        };
        let tab = self.session.in_view_id();
        self.tell_for(
            tab,
            format!("{} removed", entry.name),
            None,
            Some(("Undo".into(), undo)),
            WINDOW_NOTICE_TIME,
            cx,
        );
    }

    /// Puts back an engine just taken away, and what it was chosen for.
    pub(super) fn put_engine_back(
        &mut self,
        entry: EngineEntry,
        searched: bool,
        for_images: bool,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.browser.read(cx).settings().clone();
        let bang = entry.bang.clone();
        settings.add_engine(entry, None);
        let engine = settings.engines_added().find(|engine| engine.bang == bang);
        if let Some(engine) = engine {
            if searched {
                settings.set_search_engine(&engine);
            }
            if for_images {
                settings.set_image_search_engine(Some(&engine));
            }
        }
        self.change_settings(settings, cx);
    }

    /// The dialog, drawn over everything while it is up and while it fades.
    pub(super) fn engine_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let card = &self.engine_card;
        let shell = cx.weak_entity();
        let with_shell = move |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell.update(cx, |shell, cx| act(shell, window, cx)).ok();
            }
        };
        let close = with_shell(Shell::close_engine_card);
        let submit = with_shell(Shell::submit_engine_card);
        let field =
            |id: &'static str, label: &'static str, text: &Entity<TextField>, part: EnginePart| {
                let problem = card
                    .problem
                    .as_ref()
                    .filter(|(wrong, _)| *wrong == part)
                    .map(|(_, problem)| problem.clone());
                Field::new(
                    (id, 0usize),
                    label,
                    InputGroup::new((id, 1usize), text.clone()).invalid(problem.is_some()),
                )
                .focus(&text.focus_handle(cx))
                .problem(problem)
            };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            // Each field has its line of help, or one beside it has: what is
            // wrong takes its place, and nothing moves to make room.
            .child(
                div()
                    .flex()
                    .gap(px(tokens::SPACE_3))
                    .child(div().flex_1().min_w_0().child(field(
                        "engine-name",
                        "Name",
                        &card.name,
                        EnginePart::Name,
                    )))
                    .child(
                        div().flex_none().w(px(BANG_WIDTH)).child(
                            field("engine-bang", "Bang", &card.bang, EnginePart::Bang)
                                .helper("Typed after a !"),
                        ),
                    ),
            )
            .child(
                field("engine-url", "Search address", &card.url, EnginePart::Url)
                    .helper("%s is where the words go."),
            )
            .child(
                field(
                    "engine-suggestions",
                    "Suggestions address",
                    &card.suggestions,
                    EnginePart::Suggestions,
                )
                .helper("On the same site, with %s."),
            )
            .child(
                field(
                    "engine-images",
                    "Image search address",
                    &card.images,
                    EnginePart::Images,
                )
                .helper("On the same site, with %s where the image address goes."),
            );
        let (title, action) = match card.editing {
            Some(_) => ("Edit engine", "Save"),
            None => ("Add engine", "Add"),
        };
        Dialog::new("search-engine", card.open)
            .title(title)
            .first_focus(&card.name.focus_handle(cx))
            .on_dismiss(close.clone())
            .on_submit(submit.clone())
            .child(body)
            .action(
                Button::new("search-engine-cancel")
                    .label("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
            .action(
                Button::new("search-engine-submit")
                    .label(action)
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| submit(window, cx)),
            )
    }
}
