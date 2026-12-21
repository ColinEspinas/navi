//! The downloads with room to look through them: the page at
//! `about:downloads`, which "Downloads" (`Ctrl+J`, `⇧⌘J` on a Mac) and "See all downloads"
//! in the card open. It draws the list of [`crate::downloads_list`], as the
//! card under the downloads button does: one list, the same rows, buttons
//! and highlight wherever it is. The page has it in a card under its
//! header, which says how many files are under way, as the card's does.
//!
//! The view holds what the user typed to narrow the list and a copy of the
//! downloads as the shell last gave it. It changes nothing itself: each
//! button asks the shell.

use crate::{
    built_in_page,
    downloads_list::{self, Fit, Row},
    shell::{Intent, IntentHandler},
};
use browser_core::Downloads;
use fndn::{
    Button, ButtonSize, ButtonVariant, Card, CardBody, GlideList, IconName, InputGroup, OptionRow,
    PageHeader, Shape, TextField, TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Window, div, px,
};

pub struct DownloadsPage {
    search: Entity<TextField>,
    /// Every download, as the shell last gave them.
    rows: Vec<Row>,
    on_intent: Option<IntentHandler>,
}

impl DownloadsPage {
    /// The page at `about:downloads`.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search downloads"));
        cx.subscribe(&search, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
        })
        .detach();
        Self {
            search,
            rows: Vec::new(),
            on_intent: None,
        }
    }

    /// Shows the downloads as they are now. The view is drawn again only
    /// when something of them changed.
    pub fn show(
        &mut self,
        downloads: &Downloads,
        on_intent: IntentHandler,
        cx: &mut Context<Self>,
    ) {
        self.on_intent = Some(on_intent);
        let rows = downloads_list::rows(downloads);
        if rows != self.rows {
            self.rows = rows;
            cx.notify();
        }
    }

    /// Starts over, with nothing typed. For a page opened anew.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_text("", cx));
    }

    /// What a button asks the shell for.
    fn send(&self, intent: Intent) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let on_intent = self.on_intent.clone();
        move |_, window, cx| {
            if let Some(on_intent) = &on_intent {
                on_intent(intent.clone(), window, cx);
            }
        }
    }

    /// The downloads the user looks for, with what they typed.
    fn shown(&self, cx: &App) -> (Vec<&Row>, bool) {
        let query = self.search.read(cx).text().to_string();
        let searchable = downloads_list::searchable(self.rows.len(), &query);
        // What was typed counts while its field shows.
        let query = if searchable { query } else { String::new() };
        let shown = self.rows.iter().filter(|row| row.matches(&query)).collect();
        (shown, searchable)
    }

    /// The rows the user looks for, in the list every view of the
    /// downloads has, inset as a menu's rows are.
    fn list(&self, shown: &[&Row], window: &mut Window, cx: &mut App) -> gpui::Div {
        let list = GlideList::new("downloads-page-list", px(downloads_list::ROW))
            .radius(px(OptionRow::RADIUS));
        let list = match self.on_intent.clone() {
            Some(on_intent) => downloads_list::glide(
                list,
                shown.iter().copied(),
                Fit::Page,
                &on_intent,
                window,
                cx,
            ),
            None => list,
        };
        div().p(px(tokens::SPACE_1)).child(list)
    }

    fn page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let any_ended = self.rows.iter().any(Row::has_ended);
        // With no downloads at all, there is nothing to clear.
        let empty = self.rows.is_empty();
        let mut header = PageHeader::new("Downloads");
        if let Some(under_way) = downloads_list::under_way(&self.rows) {
            header = header.description(under_way);
        }
        if !empty {
            header = header.action(
                Button::new("clear-downloads-page")
                    .icon(IconName::Trash)
                    .label("Clear list")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .tooltip("Your files stay on your computer", None::<SharedString>)
                    .disabled(!any_ended)
                    .on_click(self.send(Intent::ClearDownloads)),
            );
        }
        let (shown, searchable) = self.shown(cx);
        let list = if shown.is_empty() {
            Card::new()
                .child(CardBody::new().child(downloads_list::empty(!empty)))
                .into_any_element()
        } else {
            Card::new()
                .child(self.list(&shown, window, cx))
                .into_any_element()
        };
        let search = searchable.then(|| {
            InputGroup::new("downloads-search", self.search.clone())
                .start(IconName::MagnifyingGlass)
                .into_any_element()
        });
        built_in_page::column(
            window,
            cx,
            "downloads-page",
            [header.into_any_element()]
                .into_iter()
                .chain(search)
                .chain([list])
                .collect(),
        )
        .into_any_element()
    }
}

impl Render for DownloadsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.page(window, cx)
    }
}
