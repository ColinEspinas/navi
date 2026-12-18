//! What the user chose for the site of the page in view: its zoom, whether
//! it runs JavaScript, opens pop-ups, starts playing by itself, whether its
//! tabs are kept awake, whether its unread count shows, and what it may use
//! (notifications, the camera, the microphone, the location), with the
//! button that clears what it stored.
//!
//! The panel drops from the glyph at the start of the address field. It
//! shows what it is given and reports each change as an [`Intent`]: the
//! shell applies it, and loads the page again where the change counts only
//! from the next load. The rows are [`site_rows`], which the settings show
//! for every site with choices of its own.

use crate::{
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Command, Permissions, address,
    permissions::{Decision, Permission},
    site_settings::{Autoplay, SiteChoices},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardFooter, CardHeader, Popover,
    SegmentedControl, Shape, Switch, SwitchSize, tokens,
};
use gpui::{
    App, IntoElement, ParentElement as _, Pixels, Point, RenderOnce, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

/// A change to the choices, made with the value of the control turned.
type Edit = Rc<dyn Fn(&mut SiteChoices, usize)>;

/// Wide enough for a row's name beside a choice of three.
const WIDTH: f32 = 320.;
/// The segments of a choice of three, and of the two of autoplay.
const SEGMENT: f32 = 52.;
const AUTOPLAY_SEGMENT: f32 = 84.;

/// The permissions a site's settings show: those a site asks for most.
/// The others are decided when asked, and listed in the settings.
pub const SHOWN: [Permission; 4] = [
    Permission::Notifications,
    Permission::Camera,
    Permission::Microphone,
    Permission::Location,
];

/// The rows of what the user chose for the site of `url`: JavaScript,
/// pop-ups, autoplay, keeping its tabs awake, the unread count and the
/// permissions of [`SHOWN`]. Each change is
/// handed to the shell as an [`Intent`]. `id` keeps the controls of one
/// site apart from those of another shown beside it.
pub fn site_rows(
    id: &str,
    url: &str,
    choices: SiteChoices,
    permissions: &Permissions,
    on_intent: &IntentHandler,
) -> Vec<SettingRow> {
    let change = |edit: Edit| {
        let (url, on_intent) = (url.to_string(), on_intent.clone());
        move |value: usize, window: &mut Window, cx: &mut App| {
            let mut changed = choices;
            edit(&mut changed, value);
            on_intent(Intent::ChangeSite(url.clone(), changed), window, cx);
        }
    };
    let switched = |edit: fn(&mut SiteChoices, bool)| {
        let change = change(Rc::new(move |choices, on| edit(choices, on == 1)));
        move |on: bool, window: &mut Window, cx: &mut App| change(usize::from(on), window, cx)
    };
    let mut rows = vec![
        SettingRow::named(
            "JavaScript",
            Switch::new(format!("{id}-javascript"), choices.javascript)
                .size(SwitchSize::Sm)
                .on_change(switched(|choices, on| choices.javascript = on)),
        ),
        SettingRow::named(
            "Pop-ups",
            Switch::new(format!("{id}-popups"), choices.popups)
                .size(SwitchSize::Sm)
                .on_change(switched(|choices, on| choices.popups = on)),
        ),
        SettingRow::named(
            "Autoplay",
            Autoplay::ALL
                .iter()
                .fold(
                    SegmentedControl::new(
                        format!("{id}-autoplay"),
                        Autoplay::ALL
                            .iter()
                            .position(|autoplay| *autoplay == choices.autoplay)
                            .unwrap_or(0),
                    ),
                    |control, autoplay| control.option(autoplay.label()),
                )
                .segment_width(px(AUTOPLAY_SEGMENT))
                .shape(Shape::Rounded)
                .on_change(change(Rc::new(|choices, chosen| {
                    choices.autoplay = Autoplay::ALL[chosen];
                }))),
        ),
        // Its tabs never sleep by themselves: for a site whose page keeps
        // something going while it is out of sight, as a mail or a chat.
        SettingRow::named(
            "Keep tabs awake",
            Switch::new(format!("{id}-keep-awake"), choices.keep_awake)
                .size(SwitchSize::Sm)
                .on_change(switched(|choices, on| choices.keep_awake = on)),
        ),
        SettingRow::new(
            "Unread count",
            "Shown on pinned tabs and favorites.",
            Switch::new(format!("{id}-unread-count"), choices.unread_count)
                .size(SwitchSize::Sm)
                .on_change(switched(|choices, on| choices.unread_count = on)),
        ),
    ];
    for permission in SHOWN {
        let decided = permissions.decision(url, permission);
        let chosen = match decided {
            None => 0,
            Some(Decision::Allowed) => 1,
            Some(Decision::Refused) => 2,
        };
        let (url, on_intent) = (url.to_string(), on_intent.clone());
        rows.push(SettingRow::named(
            permission.label(),
            SegmentedControl::new(format!("{id}-{}", permission.label()), chosen)
                .option("Ask")
                .option("Allow")
                .option("Block")
                .segment_width(px(SEGMENT))
                .shape(Shape::Rounded)
                .on_change(move |chosen, window, cx| {
                    let decision = match chosen {
                        1 => Some(Decision::Allowed),
                        2 => Some(Decision::Refused),
                        _ => None,
                    };
                    on_intent(
                        Intent::SetPermission(url.clone(), permission, decision),
                        window,
                        cx,
                    );
                }),
        ));
    }
    rows
}

#[derive(IntoElement)]
pub struct SitePanel {
    open: bool,
    offset: Point<Pixels>,
    /// The address of the page in view.
    url: String,
    choices: SiteChoices,
    permissions: Permissions,
    /// The zoom of the page, as a factor: 1 for none.
    zoom: f32,
    on_intent: IntentHandler,
}

impl SitePanel {
    pub fn new(
        open: bool,
        url: &str,
        choices: SiteChoices,
        permissions: &Permissions,
        zoom: f32,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            open,
            offset: Point::default(),
            url: url.to_string(),
            choices,
            permissions: permissions.clone(),
            zoom,
            on_intent,
        }
    }

    /// How far from the top left corner of what holds it the panel drops.
    pub fn offset(mut self, offset: Point<Pixels>) -> Self {
        self.offset = offset;
        self
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
}

impl RenderOnce for SitePanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let on_intent = self.on_intent.clone();
        let intent = move |intent: Intent| {
            let on_intent = on_intent.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(intent.clone(), window, cx)
            }
        };

        // The zoom, said as the notice over the page says it, and the way
        // back to none.
        let percent = (self.zoom * 100.).round() as u32;
        let zoom = SettingRow::named(
            "Zoom",
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.ink_2)
                .child(format!("{percent}%"))
                .when(percent != 100, |zoom| {
                    zoom.child(
                        Button::new("site-zoom-reset")
                            .label("Reset")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(intent(Intent::ResetSiteZoom)),
                    )
                }),
        );
        let mut rows = vec![zoom];
        rows.extend(site_rows(
            "site-panel",
            &self.url,
            self.choices,
            &self.permissions,
            &self.on_intent,
        ));
        let last = rows.len() - 1;

        // Clearing signs the user out: it is asked for twice, in place.
        let confirming = window.use_keyed_state("site-panel-clearing", cx, |_, _| false);
        if !self.open && *confirming.read(cx) {
            confirming.update(cx, |confirming, _| *confirming = false);
        }
        let set_confirming = |to: bool| {
            let confirming = confirming.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                confirming.update(cx, |confirming, cx| {
                    *confirming = to;
                    cx.notify();
                });
            }
        };
        let footer = if *confirming.read(cx) {
            let clear = {
                let (confirming, on_intent) = (confirming.clone(), self.on_intent.clone());
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    confirming.update(cx, |confirming, _| *confirming = false);
                    on_intent(Intent::ClearSiteData, window, cx)
                }
            };
            CardFooter::new()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.ink_2)
                        .child("Signs you out of this site."),
                )
                .child(
                    Button::new("site-clear-cancel")
                        .label("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(set_confirming(false)),
                )
                .child(
                    Button::new("site-clear-confirm")
                        .label("Clear")
                        .variant(ButtonVariant::Danger)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(clear),
                )
        } else {
            // Forgetting goes further, history and permissions too: the
            // dialog it opens asks first.
            let forget = {
                let on_intent = self.on_intent.clone();
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    on_intent(Intent::Run(Command::ForgetSite), window, cx)
                }
            };
            CardFooter::new()
                .child(
                    Button::new("site-clear")
                        .label("Clear site data")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(set_confirming(true)),
                )
                .child(
                    Button::new("site-forget")
                        .label("Forget this site")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(forget),
                )
        };

        let dismiss = {
            let on_intent = self.on_intent.clone();
            move |window: &mut Window, cx: &mut App| on_intent(Intent::DismissSitePanel, window, cx)
        };
        // Under the address field, its start on the field's: the glyph it
        // drops from is there. A card as the blocker's panel is: a header,
        // a row for each setting, the one action in the footer.
        Popover::new("site-panel", self.open)
            .takes_keys(true)
            .flush()
            .offset(self.offset)
            .width(px(WIDTH))
            .on_dismiss(dismiss)
            .child(
                CardHeader::new("Site settings")
                    .description(address::site_of(&self.url).to_string()),
            )
            .children(
                rows.into_iter()
                    .enumerate()
                    .map(|(place, row)| row.dense().divided(place < last)),
            )
            .child(footer)
    }
}
