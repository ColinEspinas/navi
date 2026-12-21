//! The downloads with room to look through them: the page at
//! `about:downloads`, and the panel beside the page that `Ctrl+J` opens.
//! Both are this view, made for one place or the other, and draw the list
//! of [`crate::downloads_list`], as the card under the downloads button
//! does: one list, the same rows, buttons and highlight wherever it is.
//! The page has it in a card under its header, which says how many files
//! are under way, as the card's does; the panel has it under its head, and
//! the card's footer under it, with what clears the list.
//!
//! The view holds what the user typed to narrow the list and a copy of the
//! downloads as the shell last gave it. It changes nothing itself: each
//! button asks the shell.

use crate::{
    built_in_page,
    downloads_list::{self, Fit, Row},
    list_popover,
    shell::{Intent, IntentHandler},
    tab_face::tool,
};
use browser_core::{Command, Downloads};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, CardBody, CardFooter, GlideList,
    Icon, IconName, InputGroup, OptionRow, PageHeader, Shape, TextField, TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

/// The head of the panel, as tall as the notes' and the chat's.
const HEAD: f32 = 44.;

pub struct DownloadsPage {
    /// Where the view is: the page or the panel. Never the card.
    fit: Fit,
    search: Entity<TextField>,
    /// Every download, as the shell last gave them.
    rows: Vec<Row>,
    on_intent: Option<IntentHandler>,
    /// The keys of the command that opens and closes the panel.
    shortcut: Option<SharedString>,
}

impl DownloadsPage {
    /// The page at `about:downloads`.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::made(Fit::Page, window, cx)
    }

    /// The panel beside the page.
    pub fn panel(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::made(Fit::Panel, window, cx)
    }

    fn made(fit: Fit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search downloads"));
        cx.subscribe(&search, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
        })
        .detach();
        Self {
            fit,
            search,
            rows: Vec::new(),
            on_intent: None,
            shortcut: None,
        }
    }

    /// Shows the downloads as they are now. The view is drawn again only
    /// when something of them changed.
    pub fn show(
        &mut self,
        downloads: &Downloads,
        shortcut: Option<SharedString>,
        on_intent: IntentHandler,
        cx: &mut Context<Self>,
    ) {
        self.on_intent = Some(on_intent);
        let rows = downloads_list::rows(downloads);
        if rows != self.rows || shortcut != self.shortcut {
            self.rows = rows;
            self.shortcut = shortcut;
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
        let list = GlideList::new(
            match self.fit {
                Fit::Panel => "downloads-panel-list",
                _ => "downloads-page-list",
            },
            px(downloads_list::ROW),
        )
        .radius(px(OptionRow::RADIUS));
        let list = match self.on_intent.clone() {
            Some(on_intent) => downloads_list::glide(
                list,
                shown.iter().copied(),
                self.fit,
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

    fn panel_view(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let any_ended = self.rows.iter().any(Row::has_ended);
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_1))
            .h(px(HEAD))
            .pl(px(tokens::SPACE_3))
            .pr(px(tokens::SPACE_2))
            .child(
                Icon::new(IconName::DownloadSimple)
                    .size(px(15.))
                    .color(colors.ink_2),
            )
            .child(
                div()
                    .flex_1()
                    .pl(px(tokens::SPACE_1))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Downloads"),
            )
            .child(
                tool("downloads-panel-page", IconName::ArrowSquareOut)
                    .tooltip("Open as page", None::<SharedString>)
                    .on_click(self.send(Intent::Run(Command::ShowAllDownloads))),
            )
            .child(
                tool("downloads-panel-close", IconName::X)
                    .tooltip("Close", self.shortcut.clone())
                    .on_click(self.send(Intent::CloseDownloadsPanel)),
            );
        let (shown, searchable) = self.shown(cx);
        let search = searchable.then(|| {
            div()
                .flex_none()
                .px(px(tokens::SPACE_2))
                .pb(px(tokens::SPACE_2))
                .child(
                    InputGroup::new("downloads-panel-search", self.search.clone())
                        .start(IconName::MagnifyingGlass),
                )
        });
        let body = if shown.is_empty() {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .justify_center()
                .px(px(tokens::SPACE_4))
                .pb(px(HEAD))
                .child(downloads_list::empty(!self.rows.is_empty()))
                .into_any_element()
        } else {
            div()
                .id("downloads-panel-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(tokens::SPACE_1))
                .child(self.list(&shown, window, cx))
                .into_any_element()
        };
        // Under the list, the card's footer: what clears what has ended.
        let foot = any_ended.then(|| {
            CardFooter::new().child(
                list_popover::action("downloads-panel-clear", "Clear list", false)
                    .tooltip("Your files stay on your computer", None::<SharedString>)
                    .on_click(self.send(Intent::ClearDownloads)),
            )
        });
        div()
            .id("downloads-panel")
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .overflow_hidden()
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .child(head)
            .children(search)
            .child(body)
            .children(foot)
            .into_any_element()
    }
}

impl Render for DownloadsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.fit {
            Fit::Panel => self.panel_view(window, cx),
            Fit::Page | Fit::Card => self.page(window, cx),
        }
    }
}
