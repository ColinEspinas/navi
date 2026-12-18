//! The page of the saved sessions: each with its name, what it holds and
//! when it was saved, the first of its tabs, and what can be done with it:
//! open it in a new space or in the one shown, or delete it. See
//! [`browser_core::saved_sessions`].
//!
//! The page shows what the shell gives it, and changes nothing itself:
//! each button asks the shell.

use crate::{
    built_in_page,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Command, address,
    calendar::Clock,
    saved_sessions::{OpenInto, SavedSession, SavedSessionId},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, CardBody, CardFooter, EmptyState,
    EmptyStateSize, Icon, IconName, PageHeader, Shape, tokens,
};
use gpui::{
    AnyElement, App, Image, IntoElement, ObjectFit, ParentElement as _, RenderOnce, SharedString,
    Styled as _, StyledImage as _, Window, div, img, px,
};
use std::sync::Arc;

const SITE_ICON: f32 = 16.;
/// How many tabs of a session its card lists: the others are counted.
const TABS_LISTED: usize = 5;

/// What the page and the card that opens a session ask of the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionsAsk {
    /// Open this session, here.
    Open(SavedSessionId, OpenInto),
    /// Ask whether to delete this session, and delete it.
    Delete(SavedSessionId),
}

/// A session as the page shows it, with the icons of its tabs' sites.
pub struct SessionFace {
    pub session: SavedSession,
    /// The icon of each of its first tabs, in their order.
    pub icons: Vec<Option<Arc<Image>>>,
}

#[derive(IntoElement)]
pub struct SessionsPage {
    /// The sessions, the last saved first.
    sessions: Vec<SessionFace>,
    clock: Clock,
    /// The window has spaces to open a session in: a private one has not.
    spaces: bool,
    on_intent: IntentHandler,
}

impl SessionsPage {
    pub fn new(
        sessions: Vec<SessionFace>,
        clock: Clock,
        spaces: bool,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            sessions,
            clock,
            spaces,
            on_intent,
        }
    }

    /// What a button asks the shell for.
    fn send(&self, intent: Intent) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let on_intent = self.on_intent.clone();
        move |_, window, cx| on_intent(intent.clone(), window, cx)
    }

    fn card(&self, face: &SessionFace, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let saved = &face.session;
        let id = saved.id.as_u64() as usize;
        let about = format!("{} · {}", saved.summary(), self.clock.when(saved.saved_at));
        let listed: Vec<AnyElement> = saved
            .tabs()
            .take(TABS_LISTED)
            .zip(face.icons.iter().chain(std::iter::repeat(&None)))
            .enumerate()
            .map(|(place, (tab, icon))| {
                let icon = match icon {
                    Some(icon) => img(icon.clone())
                        .flex_none()
                        .size(px(SITE_ICON))
                        .rounded(px(3.))
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => Icon::new(IconName::Globe)
                        .size(px(SITE_ICON))
                        .color(colors.ink_3)
                        .into_any_element(),
                };
                CardBody::new()
                    .divided(place > 0)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(tokens::SPACE_3))
                            .child(icon)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(SharedString::from(tab.label().to_string())),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .max_w(px(220.))
                                    .truncate()
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child(address::site_of(&tab.url).to_string()),
                            ),
                    )
                    .into_any_element()
            })
            .collect();
        let more = saved.tab_count().saturating_sub(TABS_LISTED);
        let more = (more > 0).then(|| {
            CardBody::new().divided(true).child(
                div()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_2)
                    .child(match more {
                        1 => "1 more tab".to_string(),
                        more => format!("{more} more tabs"),
                    }),
            )
        });
        let button = |name: &'static str, label: &'static str, variant: ButtonVariant| {
            Button::new((name, id))
                .label(label)
                .variant(variant)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
        };
        let open_here = |into| Intent::PutAside(SessionsAsk::Open(saved.id, into));
        let footer = match self.spaces {
            true => CardFooter::new()
                .child(
                    button(
                        "open-session-new-space",
                        "Open in new space",
                        ButtonVariant::Secondary,
                    )
                    .on_click(self.send(open_here(OpenInto::NewSpace))),
                )
                .child(
                    button(
                        "open-session-here",
                        "Open in this space",
                        ButtonVariant::Ghost,
                    )
                    .on_click(self.send(open_here(OpenInto::ShownSpace))),
                ),
            false => CardFooter::new().child(
                button("open-session-here", "Open", ButtonVariant::Secondary)
                    .on_click(self.send(open_here(OpenInto::ShownSpace))),
            ),
        }
        .child(div().flex_1())
        .child(
            button("delete-session", "Delete", ButtonVariant::Ghost)
                .on_click(self.send(Intent::PutAside(SessionsAsk::Delete(saved.id)))),
        );
        Card::new()
            .title(saved.name.clone())
            .description(about)
            .children(listed)
            .children(more)
            .child(footer)
            .into_any_element()
    }
}

impl RenderOnce for SessionsPage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let header = PageHeader::new("Saved sessions")
            .description("Tabs you saved to open again later.")
            .action(
                Button::new("save-session")
                    .icon(IconName::BookmarkSimple)
                    .label("Save tabs")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .disabled(!self.spaces)
                    .on_click(self.send(Intent::Run(Command::SaveSession))),
            );
        let mut children = vec![header.into_any_element()];
        if self.sessions.is_empty() {
            children.push(
                Card::new()
                    .child(
                        CardBody::new().child(
                            EmptyState::new("No saved sessions")
                                .hint("Save the tabs of a space to open them again later.")
                                .icon(IconName::BookmarkSimple)
                                .size(EmptyStateSize::Block),
                        ),
                    )
                    .into_any_element(),
            );
        }
        for face in &self.sessions {
            children.push(self.card(face, cx));
        }
        built_in_page::column("sessions-page", children)
    }
}

/// The faces of `sessions`, the last saved first, with the icons of the
/// sites of the tabs each lists, as `icon` finds them.
pub fn faces<'a>(
    sessions: impl IntoIterator<Item = &'a SavedSession>,
    icon: impl Fn(&str) -> Option<Arc<Image>>,
) -> Vec<SessionFace> {
    sessions
        .into_iter()
        .map(|saved| SessionFace {
            icons: saved
                .tabs()
                .take(TABS_LISTED)
                .map(|tab| icon(address::site_of(&tab.url)))
                .collect(),
            session: saved.clone(),
        })
        .collect()
}
