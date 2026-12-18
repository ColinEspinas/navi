//! The list of the installed apps: each with its icon, its name and its
//! site, a way to open its window and one to uninstall it.
//!
//! The page shows what the shell gives it. Apps are installed from the
//! menu of a tab or the command bar, on the page of their site.

use crate::{
    built_in_page,
    shell::{Intent, IntentHandler},
};
use browser_core::web_apps::InstalledApp;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, CardBody, EmptyState,
    EmptyStateSize, IconName, PageHeader, Shape, Tag, TagSize, tokens,
};
use gpui::{
    AnyElement, App, Image, IntoElement, ObjectFit, ParentElement as _, RenderOnce, SharedString,
    Styled as _, StyledImage as _, Window, div, img, px,
};
use std::sync::Arc;

/// How large an app's icon is in its row.
const ICON: f32 = 32.;

#[derive(IntoElement)]
pub struct AppsPage {
    /// The apps, the first installed first, with their icons.
    apps: Vec<(InstalledApp, Option<Arc<Image>>)>,
    on_intent: IntentHandler,
}

impl AppsPage {
    pub fn new(apps: Vec<(InstalledApp, Option<Arc<Image>>)>, on_intent: IntentHandler) -> Self {
        Self { apps, on_intent }
    }

    fn row(
        &self,
        app: &InstalledApp,
        icon: Option<&Arc<Image>>,
        divided: bool,
        cx: &App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let id = app.id;
        let icon = match icon {
            Some(icon) => img(icon.clone())
                .size(px(ICON))
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => fndn::Icon::new(IconName::Globe)
                .size(px(20.))
                .color(colors.ink_2)
                .into_any_element(),
        };
        let (open, uninstall) = (self.on_intent.clone(), self.on_intent.clone());
        let name = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .text_color(colors.ink)
                    .child(app.name.clone()),
            );
        let name = if app.storage.is_some() {
            name.child(Tag::new("Own sign-ins").size(TagSize::Sm))
        } else {
            name
        };
        CardBody::new()
            .divided(divided)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(ICON))
                            .child(icon),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(name)
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(tokens::TEXT_SM))
                                    .text_color(colors.ink_2)
                                    .child(app.site().to_string()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(tokens::SPACE_2))
                            .child(
                                Button::new(SharedString::from(format!("open-app-{}", id.name())))
                                    .label("Open")
                                    .size(ButtonSize::Sm)
                                    .shape(Shape::Rounded)
                                    .variant(ButtonVariant::Secondary)
                                    .on_click(move |_, window, cx| {
                                        open(Intent::OpenApp(id), window, cx)
                                    }),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "uninstall-app-{}",
                                    id.name()
                                )))
                                .label("Uninstall")
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .variant(ButtonVariant::Ghost)
                                .on_click(
                                    move |_, window, cx| {
                                        uninstall(Intent::AskToUninstallApp(id), window, cx)
                                    },
                                ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl RenderOnce for AppsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let header = PageHeader::new("Apps")
            .description("Sites installed as apps open in their own window.");
        let mut children = vec![header.into_any_element()];
        if self.apps.is_empty() {
            children.push(
                Card::new()
                    .child(
                        CardBody::new().child(
                            EmptyState::new("No apps yet")
                                .hint("To install a site, open its tab's menu and choose Install as app.")
                                .icon(IconName::Cube)
                                .size(EmptyStateSize::Block),
                        ),
                    )
                    .into_any_element(),
            );
        } else {
            let last = self.apps.len() - 1;
            let rows: Vec<AnyElement> = self
                .apps
                .iter()
                .enumerate()
                .map(|(place, (app, icon))| self.row(app, icon.as_ref(), place < last, cx))
                .collect();
            children.push(Card::new().children(rows).into_any_element());
        }
        built_in_page::column(window, cx, "apps-page", children)
    }
}
