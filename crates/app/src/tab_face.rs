//! What a tab shows of itself wherever the tabs are listed: its title, the
//! icon of its site, whether its page is loading, whether it sounds or is
//! muted, and for a pinned tab or a favorite, what its page says is unread.
//!
//! The sidebar and the tab strip both draw from it, so a tab looks the same
//! in every layout.
//!
//! What is unread is read from the page's title (see
//! [`browser_core::unread`]), and shown only where the title is not, or not
//! whole: on a pinned tab's row, at its end, where the pin is; on a
//! favorite's tile; over the icon of a pinned tab in the rail and the strip.
//! A tab that is not pinned shows its title, count and all. The count is
//! fndn's, as its sidebar's rows have one; something new with no number is
//! the dot a live folder's unread items have. A tab that sleeps keeps the
//! count its page told last, faded as its icon is: no page is loaded to
//! know more.

use crate::row_end::{self, RowButton};
use crate::shell::{Intent, IntentHandler};
use crate::site_icons::{self, SiteIcons};
use browser_core::{
    BuiltIn, Pick, Session, Tab, TabId, address,
    media::Sound,
    site_settings::SiteSettings,
    unread::{self, Unread},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Count, CountVariant, Icon, IconName,
    Shape, Spinner,
    motion::{self, Timing, mix},
};
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, Image, IntoElement, ParentElement as _, Rgba,
    SharedString, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

/// The side of a site's icon.
pub const SITE_ICON: f32 = 16.;
/// How opaque the icon of a tab that sleeps is.
const ASLEEP: f32 = 0.5;
/// The side of the sparkle of a tab whose name Claude made.
const TIDIED_MARK: f32 = 12.;
/// The dot of something unread.
const UNREAD_DOT: f32 = 6.;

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
    /// A private tab, which is never pinned.
    pub private: bool,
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
    /// What its page's title says is unread: for a pinned tab or a
    /// favorite alone, of a site that shows it. Its title is then without
    /// it.
    pub unread: Option<Unread>,
}

/// Where a tab stands among the tabs of its split, in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitEnd {
    First,
    Middle,
    Last,
}

impl TabFace {
    /// The faces of the session's tabs, in their order, the pinned ones
    /// with what is unread on the `sites` that show it.
    pub fn all(session: &Session, icons: &SiteIcons, sites: &SiteSettings) -> Vec<Self> {
        let shown = session.shown_tabs();
        session
            .tabs()
            .iter()
            .enumerate()
            .map(|(position, tab)| {
                let mut face = Self::of(tab, session.active_id(), icons);
                face.read_unread(tab, sites);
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
    /// back to its pinned address, as a pinned tab does. Each has what is
    /// unread on the `sites` that show it.
    pub fn favorites(session: &Session, icons: &SiteIcons, sites: &SiteSettings) -> Vec<Self> {
        session
            .favorites()
            .iter()
            .enumerate()
            .map(|(position, tab)| {
                let mut face = Self::of(tab, session.active_id(), icons);
                face.read_unread(tab, sites);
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
            private: tab.is_private(),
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
            unread: None,
        }
    }

    /// Reads what the title of `tab`, pinned or a favorite, says is unread,
    /// unless its site is one of `sites` that hide it. The title is then
    /// without it, unless the user named the tab.
    fn read_unread(&mut self, tab: &Tab, sites: &SiteSettings) {
        if !(tab.is_pinned() || tab.is_favorite()) || !sites.choices(tab.url()).unread_count {
            return;
        }
        let Some(told) = unread::told(tab.title(), address::site_of(tab.url())) else {
            return;
        };
        self.unread = Some(told.unread);
        if tab.name().is_none() {
            self.title = told.title.into();
        }
    }

    /// What a tooltip tells of the tab: its title, and what is unread.
    pub fn told(&self) -> SharedString {
        match self.unread {
            Some(unread) => format!("{} · {}", self.title, unread_words(unread)).into(),
            None => self.title.clone(),
        }
    }

    /// The dot of something unread over the top right corner of the tab's
    /// icon, where the icon is all that shows of the tab: `shown` as far as
    /// it is. It goes in a box of [`SITE_ICON`] the icon is in.
    pub fn unread_corner(&self, shown: f32, cx: &App) -> Option<AnyElement> {
        self.unread.and_then(|_| corner_dot(shown, cx))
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
    pub fn sound_button(&self, on_intent: IntentHandler) -> Option<RowButton> {
        let sound = self.sound?;
        let id = self.id;
        let (icon, label) = match sound {
            Sound::Playing => (IconName::SpeakerHigh, "Mute tab"),
            Sound::Muted => (IconName::SpeakerSlash, "Unmute tab"),
        };
        Some(
            RowButton::new(self.key("tab-sound"), icon, move |window, cx| {
                on_intent(Intent::ToggleMuted(id), window, cx);
            })
            .tooltip(label),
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
        let resting = resting(self.asleep);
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

/// How opaque the icon of a tab is: faded while it sleeps. What is unread
/// in it is not: it still waits.
pub fn resting(asleep: bool) -> f32 {
    if asleep { ASLEEP } else { 1. }
}

/// The dot of something unread, in the accent: a live folder's unread
/// items have it too.
pub fn unread_dot(cx: &App) -> Div {
    div()
        .flex_none()
        .size(px(UNREAD_DOT))
        .rounded_full()
        .bg(cx.theme().colors().accent)
}

/// The dot of something unread over the top right corner of an icon, `shown`
/// as far as it is, in a box of the icon's size.
pub fn corner_dot(shown: f32, cx: &App) -> Option<AnyElement> {
    (shown > 0.).then(|| {
        div()
            .absolute()
            .top(px(-2.))
            .right(px(-2.))
            .opacity(shown)
            .child(unread_dot(cx))
            .into_any_element()
    })
}

/// What is unread, as every place that has the room marks it: the count in
/// the accent, or the dot of something new with no number.
pub fn unread_mark(unread: Unread, cx: &App) -> AnyElement {
    match unread.badge() {
        Some(count) => Count::new(count)
            .variant(CountVariant::Solid)
            .into_any_element(),
        None => unread_dot(cx).into_any_element(),
    }
}

/// What is unread at the end of a row, in the box of its end (`row_end`),
/// which a long count widens towards the title.
pub fn unread_end(unread: Unread, cx: &App) -> Div {
    // What a count of one figure leaves on each side of it in the box.
    const SIDE: f32 = 2.;
    row_end::boxed()
        .w_auto()
        .min_w(px(row_end::SIZE))
        .px(px(SIDE))
        .child(unread_mark(unread, cx))
}

/// What is unread, in words: "3 unread".
pub fn unread_words(unread: Unread) -> String {
    match unread {
        Unread::Count { count, more } => {
            format!("{count}{} unread", if more { "+" } else { "" })
        }
        Unread::New => "something new".into(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{
        session::{PageUpdate, Placement},
        site_settings::SiteChoices,
    };

    /// The faces of a session of three tabs titled `title`: one pinned,
    /// one a favorite, one neither.
    fn faces_of(title: &str, sites: &SiteSettings) -> (Vec<TabFace>, Vec<TabFace>) {
        let mut session = Session::new();
        let ids: Vec<TabId> = ["pinned", "favorite", "other"]
            .iter()
            .map(|name| {
                let id = session.open(format!("https://{name}.example/"), Placement::End, false);
                session.update(id, PageUpdate::Title(title.to_string()));
                id
            })
            .collect();
        session.pin(ids[0]);
        session.add_favorite(ids[1], None);
        let icons = SiteIcons::default();
        (
            TabFace::all(&session, &icons, sites),
            TabFace::favorites(&session, &icons, sites),
        )
    }

    #[test]
    fn a_pinned_tab_and_a_favorite_show_what_is_unread_and_not_in_their_titles() {
        let (tabs, favorites) = faces_of("(3) Inbox", &SiteSettings::default());
        let pinned = tabs.iter().find(|face| face.pinned).expect("a pinned tab");
        assert_eq!(pinned.unread, Some(Unread::count(3)));
        assert_eq!(pinned.title.as_ref(), "Inbox");
        assert_eq!(favorites[0].unread, Some(Unread::count(3)));
        assert_eq!(favorites[0].title.as_ref(), "Inbox");
        // Another tab shows its title, which says it.
        let other = tabs.iter().find(|face| !face.pinned).expect("another tab");
        assert_eq!(other.unread, None);
        assert_eq!(other.title.as_ref(), "(3) Inbox");
    }

    #[test]
    fn a_tooltip_says_what_the_count_counts() {
        let sites = SiteSettings::default();
        let told = |title| faces_of(title, &sites).1[0].told();
        assert_eq!(told("(3) Inbox").as_ref(), "Inbox · 3 unread");
        assert_eq!(told("(20+) Inbox").as_ref(), "Inbox · 20+ unread");
        assert_eq!(told("• Inbox").as_ref(), "Inbox · something new");
        assert_eq!(told("Inbox").as_ref(), "Inbox");
    }

    #[test]
    fn a_site_that_hides_its_count_keeps_its_title_whole() {
        let mut sites = SiteSettings::default();
        sites.set(
            "https://pinned.example/",
            SiteChoices {
                unread_count: false,
                ..SiteChoices::default()
            },
        );
        let (tabs, favorites) = faces_of("(3) Inbox", &sites);
        let pinned = tabs.iter().find(|face| face.pinned).expect("a pinned tab");
        assert_eq!(pinned.unread, None);
        assert_eq!(pinned.title.as_ref(), "(3) Inbox");
        // The other site still shows it.
        assert_eq!(favorites[0].unread, Some(Unread::count(3)));
    }
}
