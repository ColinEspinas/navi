//! The address field: where the user is, and the way to go elsewhere.
//!
//! It is fndn's subtle field, as an address bar in chrome has it, that says
//! the site of the page in view, or its whole address where there is room.
//! Pressing it opens the command bar on that address: nothing is typed in the
//! field itself. At its end, on a page of the web, is the blocker's button,
//! from which the blocker's panel drops; its glyph there opens the site's
//! settings, which drop from it.
//!
//! It stands in the sidebar or in a bar at the top of the window, as the
//! layout has it, and is the same thing in both.

use crate::{
    blocking_figures::grouped,
    blocking_panel::BlockingPanel,
    command_bar,
    link_drop::{self, ImageZone},
    navigation::shortcut,
    shell::{Intent, IntentHandler},
    site_panel::SitePanel,
    translate_button::{TranslateButton, TranslateHere},
};
use browser_core::{BuiltIn, Command, Keymap, Tab, address};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, IconName, Shape, Tooltip,
    motion::{self, mix},
    tokens,
};
use gpui::{
    App, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px,
};

/// The insets and the glyph's cell are those of a row of the sidebar: there
/// the field's glyph stands over the rows' glyphs.
const INSET: f32 = 8.;
const GLYPH_BOX: f32 = 20.;
const GLYPH: f32 = 16.;
/// How far under the field the blocker's panel opens: a popover stands
/// this close to what opens it.
const PANEL_GAP: f32 = 6.;
/// The height of the blocker's button, fndn's smallest. It stands as far
/// from the end of the field as from its top and bottom.
const BUTTON: f32 = 24.;

/// What the field says on the settings at `url`: the section, after the
/// general one, which is the settings themselves.
fn settings_shown(url: &str) -> &'static str {
    use browser_core::settings_sections::Section;
    match Section::of_url(url).unwrap_or_default() {
        Section::General => BuiltIn::Settings.title(),
        Section::Search => "Settings · Search",
        Section::Appearance => "Settings · Appearance",
        Section::Privacy => "Settings · Privacy",
        Section::Agents => "Settings · Agents",
        Section::Shortcuts => "Settings · Shortcuts",
    }
}

/// The corners of a field `height` tall, as fndn's controls have them: the
/// chip's up to 28px, the control's from 32px.
fn radius(height: f32) -> f32 {
    if height <= 28. {
        tokens::RADIUS_CHIP
    } else {
        tokens::RADIUS_CONTROL
    }
}

/// The blocker on the page in view, as the address field tells it.
pub struct BlockerHere {
    /// It keeps something out of this page.
    pub at_work: bool,
    /// How many requests it refused to the page.
    pub refused: u64,
    /// What it does here, in full: drops from the address field.
    pub panel: BlockingPanel,
}

/// How much of the address the field says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// Whose page it is: there is little room.
    Site,
    /// The address, less what says nothing.
    Address,
}

#[derive(IntoElement)]
pub struct AddressField {
    glyph: IconName,
    /// The page in view is of a site whose certificate is not trusted, and
    /// the user went on to it all the same.
    trusted_anyway: bool,
    /// The tab in view is a private one.
    private: bool,
    text: SharedString,
    blocker: Option<BlockerHere>,
    /// The settings of the site of the page in view, on a page of the web.
    site: Option<SitePanel>,
    shortcut: Option<SharedString>,
    /// The page has an article: `Some(true)` while it shows it alone.
    reader: Option<bool>,
    reader_shortcut: Option<SharedString>,
    /// The page is in a language the user does not read.
    translate: Option<TranslateHere>,
    height: f32,
    /// How opaque what is written in it is, and how far it has drifted
    /// towards its start: the sidebar folds over it.
    copy: f32,
    drift: f32,
    /// An image is carried over the field.
    image_over: bool,
    on_intent: IntentHandler,
}

impl AddressField {
    /// The field for `tab`, the one in view, `height` tall.
    pub fn new(
        tab: Option<&Tab>,
        shown: Shown,
        height: f32,
        blocker: Option<BlockerHere>,
        keymap: &Keymap,
        on_intent: IntentHandler,
    ) -> Self {
        let (glyph, text) = match tab.map(|tab| (tab.built_in(), tab.url())) {
            // Nowhere yet: the field says what it is for.
            None | Some((Some(BuiltIn::NewTab), _)) => {
                (IconName::MagnifyingGlass, "Search or enter an address")
            }
            Some((Some(BuiltIn::Settings), url)) => (IconName::Gear, settings_shown(url)),
            // The address typed, which names no page.
            Some((Some(BuiltIn::NoSuchPage), url)) => (IconName::File, address::display(url)),
            Some((Some(page @ BuiltIn::History), _)) => {
                (IconName::ClockCounterClockwise, page.title())
            }
            Some((Some(page @ BuiltIn::Archive), _)) => (IconName::Stack, page.title()),
            Some((Some(page @ BuiltIn::Passwords), _)) => (IconName::Lock, page.title()),
            Some((Some(page @ BuiltIn::Autofill), _)) => (IconName::CreditCard, page.title()),
            Some((Some(page @ BuiltIn::Mods), _)) => (IconName::Package, page.title()),
            Some((Some(page @ BuiltIn::PrivacyReport), _)) => (IconName::ChartBar, page.title()),
            Some((Some(page @ BuiltIn::Downloads), _)) => (IconName::DownloadSimple, page.title()),
            Some((Some(page @ BuiltIn::Apps), _)) => (IconName::Cube, page.title()),
            Some((Some(page @ BuiltIn::Sessions), _)) => (IconName::BookmarkSimple, page.title()),
            Some((Some(page @ BuiltIn::Welcome), _)) => (IconName::RocketLaunch, page.title()),
            Some((Some(page @ BuiltIn::WhatsNew), _)) => (IconName::Star, page.title()),
            Some((Some(BuiltIn::ModPage), _)) => (IconName::Package, tab.map_or("", Tab::title)),
            Some((None, url)) => (
                // No lock where nothing was reached: the address alone
                // promises nothing of who would have answered.
                if url.starts_with("https://") && tab.is_none_or(|tab| tab.load_failed().is_none())
                {
                    IconName::Lock
                } else {
                    IconName::Globe
                },
                match shown {
                    Shown::Site => address::site_shown(url),
                    Shown::Address => address::display(url),
                },
            ),
        };
        Self {
            glyph,
            trusted_anyway: false,
            private: tab.is_some_and(|tab| tab.is_private()),
            text: text.to_string().into(),
            // The sidebar's field is narrower than the panel.
            blocker: blocker.map(|here| BlockerHere {
                panel: here.panel.at_start(shown == Shown::Site),
                ..here
            }),
            site: None,
            shortcut: shortcut(keymap, Command::EditAddress),
            reader: None,
            reader_shortcut: shortcut(keymap, Command::ReaderView),
            translate: None,
            height,
            copy: 1.,
            drift: 0.,
            image_over: false,
            on_intent,
        }
    }

    /// Says that the page in view is of a site whose certificate is not
    /// trusted, which the user went on to all the same: in red, in place of
    /// the lock.
    pub fn trusted_anyway(mut self, trusted_anyway: bool) -> Self {
        if trusted_anyway {
            self.trusted_anyway = true;
            self.glyph = IconName::WarningCircle;
        }
        self
    }

    /// Offers reader view for the page, which has an article, at the end
    /// of the field: `Some(true)` while the page shows it alone.
    pub fn reader(mut self, reader: Option<bool>) -> Self {
        self.reader = reader;
        self
    }

    /// Has the glyph open the settings of the site of the page in view,
    /// which drop from it.
    pub fn site_panel(mut self, panel: Option<SitePanel>) -> Self {
        self.site = panel;
        self
    }

    /// Offers translating the page, which is in a language the user does
    /// not read, at the end of the field, before reader view.
    pub fn translate(mut self, translate: Option<TranslateHere>) -> Self {
        self.translate = translate;
        self
    }

    /// Says that an image is carried over the field, which would take it.
    pub fn image_over(mut self, over: bool) -> Self {
        self.image_over = over;
        self
    }

    /// Fades what is written in the field to `copy` and moves it `drift`
    /// towards its start, as the sidebar that holds it folds.
    pub fn folding(mut self, copy: f32, drift: f32) -> Self {
        self.copy = copy;
        self.drift = drift;
        self
    }
}

impl RenderOnce for AddressField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            glyph,
            trusted_anyway,
            private,
            text,
            blocker,
            site,
            shortcut,
            reader,
            reader_shortcut,
            translate,
            height,
            copy,
            drift,
            image_over,
            on_intent,
        } = self;
        let (hovered, on_hover) = motion::hover("address-hover", window, cx);
        let edit = {
            let on_intent = on_intent.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(Command::EditAddress), window, cx)
            }
        };

        let has_blocker = blocker.is_some() && copy > 0.;
        // Reader view, before the blocker's button: as quiet, and pressed
        // while the page shows its article alone.
        let reader = reader.filter(|_| copy > 0.).map(|on| {
            let on_intent = on_intent.clone();
            div()
                .flex_none()
                .when(!has_blocker, |reader| reader.mr(px((height - BUTTON) / 2.)))
                .opacity(copy)
                .child(
                    Button::new("reader-view")
                        .icon(IconName::Article)
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .shape(Shape::Rounded)
                        .muted()
                        .open(on)
                        .tooltip(
                            if on {
                                "Leave reader view"
                            } else {
                                "Reader view"
                            },
                            reader_shortcut,
                        )
                        .on_click(move |_, window, cx| {
                            on_intent(Intent::Run(Command::ReaderView), window, cx)
                        }),
                )
        });
        // Translating, before reader view: as quiet, its panel dropping to
        // under the field.
        let has_after = has_blocker || reader.is_some();
        let translate = translate.filter(|_| copy > 0.).map(|here| {
            let drop = px(BUTTON + (height - BUTTON) / 2. + PANEL_GAP);
            div()
                .flex_none()
                .when(!has_after, |translate| {
                    translate.mr(px((height - BUTTON) / 2.))
                })
                .opacity(copy)
                .child(TranslateButton::new(here, drop, on_intent.clone()))
        });
        let glyph = site_glyph(
            glyph,
            trusted_anyway,
            site.as_ref().map(SitePanel::is_open),
            on_intent.clone(),
            window,
            cx,
        );
        // An open panel stands where a tooltip would.
        let site_open = site.as_ref().is_some_and(SitePanel::is_open);
        let blocker_open = blocker.as_ref().is_some_and(|here| here.panel.is_open());
        let panel_open = blocker_open || site_open;
        let (button, panel) = match blocker {
            Some(here) => {
                let said = if here.at_work {
                    "Blocking on this site"
                } else {
                    "Blocking off for this site"
                };
                // Pressing outside the open panel closes it, and the button
                // is outside it: what the panel was when the button was
                // pressed says whether releasing it opens the panel.
                let pressed_open = window.use_keyed_state("blocker-here-press", cx, |_, _| false);
                let note_press = {
                    let pressed_open = pressed_open.clone();
                    move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                        pressed_open.update(cx, |was_open, _| *was_open = blocker_open);
                    }
                };
                // fndn's button inside a field: ghost, the smallest, with a
                // field's corners, quiet until the pointer is on it. It
                // keeps the pressed fill while its panel is open.
                let button = Button::new("blocker-here")
                    .icon(if here.at_work {
                        IconName::EyeSlash
                    } else {
                        IconName::Eye
                    })
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .shape(Shape::Rounded)
                    .muted()
                    .open(blocker_open)
                    .when(here.refused > 0, |button| {
                        button.label(match here.refused {
                            0..1000 => grouped(here.refused),
                            _ => "999+".to_string(),
                        })
                    })
                    .when(!panel_open, |button| {
                        button.tooltip(said, None::<SharedString>)
                    })
                    .on_click(move |_, window, cx| {
                        if !*pressed_open.read(cx) {
                            on_intent(Intent::Run(Command::ShowBlocking), window, cx)
                        }
                    });
                let button = div()
                    .flex_none()
                    .mr(px((height - BUTTON) / 2.))
                    .opacity(copy)
                    .on_mouse_down(MouseButton::Left, note_press)
                    .child(button);
                (Some(button), Some(here.panel))
            }
            None => (None, None),
        };
        let button = button.filter(|_| copy > 0.);

        // The part that opens the address for editing. The blocker's button
        // stands beside it, in the same field: the pointer on the button is
        // not on the address.
        let address = div()
            .id("address")
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .h_full()
            .px(px(INSET))
            .gap(px(6.))
            .cursor_pointer()
            .on_hover(on_hover)
            .when(!panel_open, |address| {
                address.tooltip(move |_, cx| Tooltip::build("Edit address", shortcut.clone(), cx))
            })
            .on_click(edit)
            .child(glyph)
            .when(copy > 0., |address| {
                address.child(
                    div()
                        .relative()
                        .left(px(-drift))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .opacity(copy)
                        .child(text),
                )
            })
            // The mark of a private tab, for the layouts that show no list
            // of tabs to tell it by.
            .when(private && copy > 0., |address| {
                address.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(4.))
                        .opacity(copy)
                        .text_size(px(tokens::TEXT_XS))
                        // The word says something and reads in ink-2; its
                        // icon is decoration.
                        .text_color(colors.ink_2)
                        .child(
                            Icon::new(IconName::Detective)
                                .size(px(14.))
                                .color(colors.ink_3),
                        )
                        .child("Private"),
                )
            });
        // fndn's subtle field: the inset grey at rest, the hover fill under
        // the pointer, and a field's corners for its height. It cuts what it
        // holds while the sidebar folds it only: at rest the focus ring of a
        // button in it reaches past it.
        let field =
            div()
                .flex()
                .items_center()
                .h(px(height))
                .rounded(px(radius(height)))
                .when(copy < 1., |field| field.overflow_hidden())
                .bg(mix(colors.inset, colors.hover, hovered))
                .text_color(colors.ink_2)
                .relative()
                .child(link_drop::image_zone(ImageZone::Address))
                .map(|field| match image_over {
                    true => {
                        field
                            .child(div().flex().flex_1().min_w_0().px(px(INSET)).child(
                                command_bar::drop_prompt(command_bar::DROP_PROMPT_SHORT, cx),
                            ))
                            .child(command_bar::drop_ring(radius(height), cx))
                    }
                    false => field
                        .child(address)
                        .children(translate)
                        .children(reader)
                        .children(button),
                });

        // The panel drops from under the field, whatever the field's width.
        div()
            .relative()
            .w_full()
            .child(field)
            .when_some(panel, |field, panel| {
                field.child(panel.offset(point(px(0.), px(height + PANEL_GAP))))
            })
            .when_some(site, |field, panel| {
                field.child(panel.offset(point(px(0.), px(height + PANEL_GAP))))
            })
    }
}

/// The glyph at the start of the field. On a page of the web, `site_open`
/// says whether the site's settings are open: the glyph is their button,
/// with the pressed fill of a ghost button while they are open, and under
/// the pointer, where the field around it has the hover fill. Elsewhere it only says where the user is.
fn site_glyph(
    glyph: IconName,
    trusted_anyway: bool,
    site_open: Option<bool>,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    let colors = cx.theme().colors();
    let icon = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(GLYPH_BOX))
        .rounded(px(tokens::RADIUS_CHIP))
        .when(trusted_anyway, |glyph| glyph.text_color(colors.red))
        .child(Icon::new(glyph).size(px(GLYPH)));
    let Some(open) = site_open else {
        return icon.into_any_element();
    };
    // Pressing outside the open panel closes it, and the glyph is outside
    // it: what the panel was when the glyph was pressed says whether
    // releasing it opens the panel, as for the blocker's button.
    let pressed_open = window.use_keyed_state("site-glyph-press", cx, |_, _| false);
    let note_press = {
        let pressed_open = pressed_open.clone();
        move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            pressed_open.update(cx, |was_open, _| *was_open = open);
        }
    };
    icon.id("site-glyph")
        .cursor_pointer()
        .when(open, |icon| icon.bg(colors.hover_2))
        .when(!open, |icon| {
            icon.hover(|icon| icon.bg(colors.hover_2))
                .tooltip(|_, cx| Tooltip::build("Site settings", None::<SharedString>, cx))
        })
        .on_mouse_down(MouseButton::Left, note_press)
        .on_click(move |_, window, cx| {
            // The press is the glyph's, not the address's under it.
            cx.stop_propagation();
            if !*pressed_open.read(cx) {
                on_intent(Intent::Run(Command::ShowSiteSettings), window, cx)
            }
        })
        .into_any_element()
}
