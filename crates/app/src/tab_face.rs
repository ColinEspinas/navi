//! What a tab shows of itself wherever the tabs are listed: its title, the
//! icon of its site, whether its page is loading, and whether it sounds or
//! is muted.
//!
//! The sidebar and the tab strip both draw from it, so a tab looks the same
//! in every layout.

use crate::shell::{Intent, IntentHandler};
use crate::site_icons::{self, SiteIcons};
use browser_core::{BuiltIn, Pick, Session, Tab, TabId, address, media::Sound};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, IconName, Shape, Spinner,
    motion::{self, Timing, mix},
};
use gpui::{
    App, ClickEvent, ElementId, Image, IntoElement, ParentElement as _, Rgba, SharedString,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

/// The side of a site's icon.
pub const SITE_ICON: f32 = 16.;
/// How opaque the icon of a tab that sleeps is.
const ASLEEP: f32 = 0.5;
/// The side of the sparkle of a tab whose name Claude made.
const TIDIED_MARK: f32 = 12.;

#[derive(Clone)]
pub struct TabFace {
    pub id: TabId,
    pub title: SharedString,
    icon: Option<Arc<Image>>,
    /// What stands for the tab when it has no icon of a site.
    glyph: IconName,
    /// The user pinned the tab: it stands with the pinned ones, before the
    /// others.
    pub pinned: bool,
    pub active: bool,
    loading: bool,
    /// The tab's page is not loaded: it loads when the user goes to it.
    asleep: bool,
    /// A menu is open over the tabs. The tab then tells no title to a
    /// pointer that rests on it, as a tooltip asked for before the menu
    /// opened would come over it; and it still hears the menu's button,
    /// see [`crate::context_menu::asked_under`].
    pub under_menu: bool,
    /// Its row has the keys of the sidebar: see [`crate::sidebar_keys`].
    pub keyed: bool,
    /// Where the tab stands in its split, if it is in one: the tabs of a
    /// split are listed together, and drawn as one.
    pub split: Option<SplitEnd>,
    /// Its split has room for another tab.
    pub split_room: bool,
    /// The tab is in the page area beside the active one.
    pub beside: bool,
    /// The tab is picked with others, to act on at once: see
    /// [`browser_core::TabSelection`].
    pub picked: bool,
    /// How many tabs a drag of this one carries: the tabs picked with it,
    /// or itself alone.
    pub carries: usize,
    /// It is picked, and another tab picked with it is carried: it goes
    /// where that one is let go, and is drawn faint meanwhile.
    pub carried_along: bool,
    /// The selection last changed from the keyboard (Escape left it): the
    /// tab looks picked or not at once.
    pub picked_at_once: bool,
    /// Where the tab is among those of its space, counted from 0.
    pub position: usize,
    /// The tab is pinned, and closing it would put it back to sleep at its
    /// pinned address: it is awake, or somewhere else.
    pub resets: bool,
    /// Its page sounds, or the user muted it.
    pub sound: Option<Sound>,
    /// Its name was made by Claude from a long title: a sparkle says so.
    pub tidied: bool,
    /// The field its name is changed in, in its row, while it is.
    pub renaming: Option<gpui::Entity<fndn::TextField>>,
}

/// Where a tab stands among the tabs of its split, in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitEnd {
    First,
    Middle,
    Last,
}

impl TabFace {
    /// The faces of the session's tabs, in their order.
    pub fn all(session: &Session, icons: &SiteIcons) -> Vec<Self> {
        let shown = session.shown_tabs();
        session
            .tabs()
            .iter()
            .enumerate()
            .map(|(position, tab)| {
                let mut face = Self::of(tab, session.active_id(), icons);
                face.position = position;
                let split = session.split_of(tab.id());
                face.split_room = split.is_some_and(|split| split.has_room());
                face.split = split.map(|split| {
                    let tabs: Vec<TabId> = split.tabs().collect();
                    match tabs.iter().position(|in_split| *in_split == tab.id()) {
                        Some(0) => SplitEnd::First,
                        Some(at) if at + 1 == tabs.len() => SplitEnd::Last,
                        _ => SplitEnd::Middle,
                    }
                });
                face.beside = !face.active && shown.contains(&tab.id());
                face
            })
            .collect()
    }

    /// The faces of the session's favorites, in their order: each closes
    /// back to its pinned address, as a pinned tab does.
    pub fn favorites(session: &Session, icons: &SiteIcons) -> Vec<Self> {
        session
            .favorites()
            .iter()
            .enumerate()
            .map(|(position, tab)| {
                let mut face = Self::of(tab, session.active_id(), icons);
                face.position = position;
                face.resets = tab.is_awake() || tab.is_away_from_pin();
                face
            })
            .collect()
    }

    /// The face of `tab`, or of a peek, which has one as a tab has.
    pub fn of(tab: &Tab, active: Option<TabId>, icons: &SiteIcons) -> Self {
        Self {
            id: tab.id(),
            title: tab.label().to_string().into(),
            // A private tab is told apart at a glance, wherever it is in
            // the list and however little of it shows. Its site's icon is
            // not even looked for: reading it marks it as used.
            icon: (!tab.is_private())
                .then(|| icons.get(address::site_of(tab.url())).cloned())
                .flatten(),
            glyph: match tab.built_in() {
                _ if tab.is_private() => IconName::Detective,
                Some(BuiltIn::NewTab) => IconName::AppWindow,
                Some(BuiltIn::Settings) => IconName::Gear,
                Some(BuiltIn::History) => IconName::ClockCounterClockwise,
                Some(BuiltIn::Archive) => IconName::Stack,
                Some(BuiltIn::Passwords) => IconName::Lock,
                Some(BuiltIn::Autofill) => IconName::CreditCard,
                Some(BuiltIn::Mods) => IconName::Package,
                Some(BuiltIn::PrivacyReport) => IconName::ChartBar,
                Some(BuiltIn::Downloads) => IconName::DownloadSimple,
                Some(BuiltIn::Apps) => IconName::Cube,
                Some(BuiltIn::Sessions) => IconName::BookmarkSimple,
                Some(BuiltIn::Welcome) => IconName::RocketLaunch,
                Some(BuiltIn::WhatsNew) => IconName::Star,
                Some(BuiltIn::ModPage) => IconName::Package,
                Some(BuiltIn::NoSuchPage) => IconName::File,
                None => IconName::Globe,
            },
            pinned: tab.is_pinned(),
            active: active == Some(tab.id()),
            loading: tab.is_loading(),
            asleep: !tab.is_awake(),
            resets: tab.is_pinned() && (tab.is_awake() || tab.is_away_from_pin()),
            under_menu: false,
            keyed: false,
            split: None,
            split_room: false,
            beside: false,
            picked: false,
            carries: 1,
            carried_along: false,
            picked_at_once: false,
            position: 0,
            sound: None,
            tidied: tab.is_tidied(),
            renaming: None,
        }
    }

    /// The small sparkle after the name of a tab Claude named from its long
    /// title, as faint as the text around it; none for another tab.
    pub fn tidied_mark(&self, opacity: f32, cx: &App) -> Option<impl IntoElement + use<>> {
        (self.tidied && opacity > 0.).then(|| {
            div().flex_none().opacity(opacity).child(
                Icon::new(IconName::Sparkle)
                    .size(px(TIDIED_MARK))
                    .color(cx.theme().colors().ink_3),
            )
        })
    }

    /// The button that mutes the tab or lets it be heard, while its page
    /// sounds or it is muted: a speaker, struck through when muted. Its
    /// glyph changes at once, as the sound does.
    pub fn sound_button(&self, on_intent: IntentHandler) -> Option<Button> {
        let sound = self.sound?;
        let id = self.id;
        let (icon, label) = match sound {
            Sound::Playing => (IconName::SpeakerHigh, "Mute tab"),
            Sound::Muted => (IconName::SpeakerSlash, "Unmute tab"),
        };
        Some(
            Button::new(self.key("tab-sound"))
                // The row has the keys, not its buttons.
                .tab_stop(false)
                .icon(icon)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted()
                .tooltip(label, None::<SharedString>)
                .on_click(move |_, window, cx| {
                    // The row under the button would take the click as its own.
                    cx.stop_propagation();
                    on_intent(Intent::ToggleMuted(id), window, cx);
                }),
        )
    }

    /// An id of this tab's own, for a part named `name`.
    pub fn key(&self, name: &'static str) -> ElementId {
        ElementId::NamedInteger(name.into(), self.id.as_u64())
    }

    /// How far the tab looks picked, from 0 to 1: its fill fades in and out
    /// as the pointer picks it, and is there or gone at once when the keys
    /// left the selection.
    pub fn picked(&self, window: &mut Window, cx: &mut App) -> f32 {
        motion::follow(
            self.key("tab-picked"),
            if self.picked { 1. } else { 0. },
            Timing::FAST.unless(self.picked_at_once),
            window,
            cx,
        )
    }

    /// The fill `fill` of the tab, washed with the accent as far as it is
    /// `picked`: fndn's selected row.
    pub fn picked_fill(fill: Rgba, picked: f32, cx: &App) -> Rgba {
        mix(fill, cx.theme().colors().accent, PICKED_TINT * picked)
    }

    /// The count of tabs a drag of this one carries, beside it as it is
    /// carried, when it carries others along.
    pub fn carried_count(&self) -> Option<impl IntoElement + use<>> {
        (self.carries > 1).then(|| {
            fndn::Count::new(self.carries.to_string())
                .variant(fndn::CountVariant::Boxed)
                .size(fndn::CountSize::Sm)
        })
    }

    /// The tab's icon, which gives its place to a spinner while the page
    /// loads: the two share one cell and cross-fade. It fills what holds it.
    /// A glyph that stands in for a site's icon is `glyph` wide.
    ///
    /// A tab that sleeps has its icon faded, as Chrome fades the icon of a
    /// tab whose page it let go: its title reads as every other's.
    pub fn icon(&self, glyph: f32, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let loading = motion::follow(
            self.key("tab-loading"),
            if self.loading { 1. } else { 0. },
            Timing::FAST,
            window,
            cx,
        );
        // A page of the web is drawn as its site is everywhere; one of the
        // browser's own, or a private tab, by its glyph.
        let icon = match &self.icon {
            None if self.glyph != IconName::Globe => Icon::new(self.glyph)
                .size(px(glyph))
                .color(colors.ink_3)
                .into_any_element(),
            icon => site_icons::mark(icon.clone(), SITE_ICON, cx),
        };
        let centered = || div().flex().items_center().justify_center();
        let resting = if self.asleep { ASLEEP } else { 1. };
        div()
            .relative()
            .size_full()
            .child(
                centered()
                    .size_full()
                    .opacity(resting * (1. - loading))
                    .child(icon),
            )
            .when(loading > 0., |cell| {
                cell.child(
                    centered()
                        .absolute()
                        .inset_0()
                        .opacity(loading)
                        .child(Spinner::new(self.key("tab-spinner")).size(px(SITE_ICON))),
                )
            })
    }
}

/// How much of the accent washes a tab picked with others: the wash of
/// fndn's selected rows, a little stronger on the sidebar's canvas.
const PICKED_TINT: f32 = 0.12;
/// How much of a tab carried along with another shows while it is.
pub const CARRIED_ALONG: f32 = 0.5;

/// How a click on a tab picks it, as the keys held say: `Ctrl` (`Cmd` on a
/// Mac) and `Shift` (see [`Pick`]).
pub fn pick_of(event: &ClickEvent, cx: &App) -> Pick {
    let held = event.modifiers();
    Pick::held(held.secondary(cx), held.shift)
}

/// A quiet icon button, as the bars around the page have them.
pub fn tool(id: impl Into<ElementId>, icon: IconName) -> Button {
    Button::new(id)
        .icon(icon)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .shape(Shape::Rounded)
        .muted()
}

/// The side of a [`tool`].
pub const TOOL: f32 = 28.;
