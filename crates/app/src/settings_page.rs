//! The settings page: what the user can choose about the browser.
//!
//! It follows fndn's settings recipe: a list of sections beside a column of
//! cards on the darker canvas, whose rows each name a setting, say in a line
//! what it does and end with its control. What is
//! easier shown than named, the theme and the layout, is chosen from small
//! pictures of the window.
//!
//! The page shows the settings it is given and reports each change as an
//! [`Intent`]; the shell keeps them, applies them and saves them. A change
//! takes effect at once: there is nothing to confirm or to save, except
//! what forgets all of something (the history, the decisions about
//! permissions, the list of downloads, the blocker's count), which cannot be
//! undone and asks first.

mod choices;
mod group;
mod passwords;
mod shortcuts;

use crate::{
    blocking::{Blocking, Status},
    blocking_figures::{Days, Hosts, Legend, Shares, Total},
    blocking_panel::kept_out,
    history_page,
    passwords::Passwords,
    profile_mods::{self, StoppedViews},
    setting_row::SettingRow,
    shell::{Forgetting, Intent, IntentHandler},
    sidebar,
    updating::Status as UpdateStatus,
};
use blocker::Ledger;
use browser_core::{
    Command, Keymap, Permissions, Settings,
    address::{Search, SearchEngine},
    blocking::{Category, Region, SiteRule},
    calendar::Clock,
    dns::{DnsServer, SecureDns},
    mods::{Mod, Mods, Origin, ViewPlace},
    settings::{Appearance, Languages, Layout, Motion},
    sleep::SleepAfter,
};
use choices::{Choices, window_picture};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, CardBody, GlideList, Icon,
    IconName, InputGroup, Mode, SegmentedControl, Select, Shape, Switch, TextField, tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};
use group::Group;
use passwords::PasswordsSettings;
use std::rc::Rc;

const SELECT_WIDTH: f32 = 176.;
/// The list of sections, as wide as the sidebar's rows need for their names.
const SECTIONS_WIDTH: f32 = 184.;
/// The column of cards, a little narrower than fndn's 720px settings page:
/// the list of sections stands beside it.
const COLUMN_WIDTH: f32 = 640.;
/// The room above the page's title.
const TOP: f32 = 32.;
const TITLE_HEIGHT: f32 = 28.;
/// Between the list of sections and the cards.
const GUTTER: f32 = 2. * tokens::SPACE_4;
/// How many days the count of refusals is drawn for.
const DAYS_DRAWN: usize = 30;
/// How many of those refused most are named.
const HOSTS_NAMED: usize = 8;
/// What the settings are sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    General,
    Appearance,
    Privacy,
    Passwords,
    Mods,
    Shortcuts,
}

impl Section {
    const ALL: [Section; 6] = [
        Section::General,
        Section::Appearance,
        Section::Privacy,
        Section::Passwords,
        Section::Mods,
        Section::Shortcuts,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Appearance => "Appearance",
            Section::Privacy => "Privacy",
            Section::Passwords => "Passwords",
            Section::Mods => "Mods",
            Section::Shortcuts => "Shortcuts",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Section::General => IconName::SlidersHorizontal,
            Section::Appearance => IconName::Palette,
            Section::Privacy => IconName::EyeSlash,
            Section::Passwords => IconName::Lock,
            Section::Mods => IconName::Package,
            Section::Shortcuts => IconName::Command,
        }
    }
}

/// Where blocking stands, as the settings tell it.
pub struct BlockingReport {
    status: Status,
    /// When the lists were fetched, in the user's words.
    fetched: Option<SharedString>,
    /// The names of the lists followed.
    lists: Vec<&'static str>,
    /// Everything refused since counting began.
    ledger: Ledger,
    clock: Clock,
}

impl BlockingReport {
    pub fn of(blocking: &Blocking, clock: &Clock) -> Self {
        let status = blocking.status();
        Self {
            status,
            fetched: match status {
                Status::Following {
                    fetched: Some(fetched),
                    // Said inside a sentence.
                } => Some(clock.when(fetched).replace("Yesterday", "yesterday").into()),
                _ => None,
            },
            lists: blocking.lists().map(|list| list.name).collect(),
            ledger: blocking.ledger(),
            clock: *clock,
        }
    }

    /// The state of blocking in a few words.
    fn summary(&self) -> SharedString {
        let lists = match self.lists.as_slice() {
            [] => "no list".to_string(),
            [one] => (*one).to_string(),
            [first @ .., last] => format!("{} and {last}", first.join(", ")),
        };
        match (self.status, &self.fetched) {
            (Status::Off, _) => "Off.".into(),
            (Status::Preparing, _) => "Downloading filter lists…".into(),
            (Status::Following { .. }, Some(fetched)) => {
                format!("Using {lists}, updated {fetched}.").into()
            }
            (Status::Following { .. }, None) => format!("Using {lists}.").into(),
            (Status::Unavailable, _) => {
                "Couldn't download the filter lists. Nothing is blocked.".into()
            }
        }
    }
}

#[derive(IntoElement)]
pub struct SettingsPage {
    /// The section on show. The shell keeps it: the page is drawn anew each
    /// time, and is found as it was left.
    section: Section,
    settings: Settings,
    /// The sites the mods have the command bar search.
    search: Search,
    /// Every mod, the shipped ones first.
    mods: Vec<Mod>,
    /// Why the views of mods stopped.
    stopped_views: StoppedViews,
    /// The names of the themes the mods give.
    themes: Vec<SharedString>,
    pages_remembered: usize,
    /// How many downloads that have ended are in the list.
    downloads_remembered: usize,
    /// Where keeping the browser up to date is.
    updates: UpdateStatus,
    /// Whether Navi is the system's browser; `None` where it cannot be told.
    default_browser: Option<bool>,
    blocking: BlockingReport,
    /// The sites the user decided permissions for, in the order of the
    /// alphabet.
    decided: Vec<Decided>,
    /// The keys in force, and the ones before the user's changes.
    keymap: Keymap,
    base_keymap: Keymap,
    /// The saved logins and the password managers read.
    passwords: Option<Entity<Passwords>>,
    on_intent: IntentHandler,
}

/// What the user decided about the permissions of one site.
struct Decided {
    site: SharedString,
    /// Each permission with its decision, in one line.
    decisions: SharedString,
}

impl SettingsPage {
    pub fn new(
        section: Section,
        settings: &Settings,
        mods: &Mods,
        blocking: BlockingReport,
        permissions: &Permissions,
        keymap: &Keymap,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            section,
            settings: settings.clone(),
            search: mods.search(settings.search()),
            mods: mods.list().to_vec(),
            stopped_views: StoppedViews::new(),
            themes: mods
                .themes()
                .iter()
                .map(|theme| theme.name.clone().into())
                .collect(),
            pages_remembered: 0,
            downloads_remembered: 0,
            updates: UpdateStatus::NotChecked,
            default_browser: None,
            blocking,
            decided: permissions
                .sites()
                .map(|site| Decided {
                    site: site.to_string().into(),
                    decisions: permissions.summary(site).into(),
                })
                .collect(),
            keymap: keymap.clone(),
            base_keymap: keymap.clone(),
            passwords: None,
            on_intent,
        }
    }

    /// Says what the keys were before the user changed them: the ones the
    /// browser comes with, as the mods changed them.
    pub fn base_keymap(mut self, base: &Keymap) -> Self {
        self.base_keymap = base.clone();
        self
    }

    /// Says why the views of mods stopped.
    pub fn stopped_views(mut self, stopped: StoppedViews) -> Self {
        self.stopped_views = stopped;
        self
    }

    /// Says how many pages the history remembers.
    pub fn pages_remembered(mut self, pages: usize) -> Self {
        self.pages_remembered = pages;
        self
    }

    /// Says where keeping the browser up to date is.
    pub fn default_browser(mut self, is_default: Option<bool>) -> Self {
        self.default_browser = is_default;
        self
    }

    pub fn updates(mut self, status: UpdateStatus) -> Self {
        self.updates = status;
        self
    }

    /// Gives the saved logins, for the section of passwords.
    pub fn passwords(mut self, passwords: Entity<Passwords>) -> Self {
        self.passwords = Some(passwords);
        self
    }

    /// Says how many downloads that have ended are in the list.
    pub fn downloads_remembered(mut self, downloads: usize) -> Self {
        self.downloads_remembered = downloads;
        self
    }

    /// What a control calls with the choice made on it: the settings are
    /// changed by `edit` and handed to the shell.
    fn change(
        &self,
        edit: fn(&mut Settings, usize),
    ) -> impl Fn(usize, &mut Window, &mut App) + 'static {
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        move |choice, window, cx| {
            let mut changed = settings.clone();
            edit(&mut changed, choice);
            on_intent(Intent::ChangeSettings(changed), window, cx);
        }
    }

    fn general(&self) -> Vec<AnyElement> {
        let reopen = self.change(|settings, on| settings.restore_tabs = on == 1);
        let suggest = self.change(|settings, on| settings.search_suggestions = on == 1);
        let update = self.change(|settings, on| settings.update_by_itself = on == 1);
        let engine = self.search.chosen().clone();
        let offered = self.search.engines().to_vec();
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let engines = offered
            .iter()
            .fold(
                Select::new(
                    "search-engine",
                    offered
                        .iter()
                        .position(|candidate| *candidate == engine)
                        .unwrap_or(0),
                    px(SELECT_WIDTH),
                ),
                |select, engine| select.option(engine.name.clone()),
            )
            .on_change({
                let offered = offered.clone();
                move |choice, window, cx| {
                    let Some(chosen) = offered.get(choice) else {
                        return;
                    };
                    let mut changed = settings.clone();
                    changed.set_search_engine(chosen);
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                }
            });
        let languages = Languages::ALL
            .iter()
            .fold(
                Select::new(
                    "languages",
                    position(&Languages::ALL, self.settings.languages),
                    px(SELECT_WIDTH),
                ),
                |select, choice| select.option(choice.label()),
            )
            .on_change(self.change(|settings, choice| settings.languages = Languages::ALL[choice]));
        let sleep = SleepAfter::ALL
            .iter()
            .fold(
                Select::new(
                    "sleep-tabs-after",
                    position(&SleepAfter::ALL, self.settings.sleep_tabs_after),
                    px(SELECT_WIDTH),
                ),
                |select, after| select.option(after.label()),
            )
            .on_change(
                self.change(|settings, choice| settings.sleep_tabs_after = SleepAfter::ALL[choice]),
            );
        vec![
            card(
                Group::new().title("Startup"),
                [SettingRow::new(
                    "Reopen tabs",
                    "Open last session's tabs on start. Pinned tabs always come back.",
                    Switch::new("restore-tabs", self.settings.restore_tabs)
                        .on_change(move |on, window, cx| reopen(usize::from(on), window, cx)),
                )]
                .into_iter()
                .chain(self.default_browser_row())
                .collect(),
            ),
            card(
                Group::new().title("Tabs"),
                vec![SettingRow::new(
                    "Put tabs to sleep",
                    "Unload tabs you haven't used for this long. Tabs playing sound, \
                     downloading or holding typed text stay loaded.",
                    sleep,
                )],
            ),
            card(
                Group::new().title("Search"),
                vec![
                    SettingRow::new(
                        "Search engine",
                        format!(
                            "Bangs search another site once, like !{} for {}.",
                            engine.bang, engine.name
                        ),
                        engines,
                    ),
                    SettingRow::new(
                        "Search suggestions",
                        suggestions_hint(&engine),
                        Switch::new("search-suggestions", self.settings.search_suggestions)
                            .on_change(move |on, window, cx| suggest(usize::from(on), window, cx)),
                    ),
                ],
            ),
            self.updates_card(update),
            card(
                Group::new().title("Language"),
                vec![SettingRow::new(
                    "Preferred languages",
                    languages_hint(
                        &Languages::System
                            .of(&crate::system::language_tags())
                            .spelled,
                    ),
                    languages,
                )],
            ),
        ]
    }

    /// Whether links from other programs open in Navi, and a way to have
    /// them do. Nothing where the system cannot be asked.
    fn default_browser_row(&self) -> Option<SettingRow> {
        let is_default = self.default_browser?;
        let on_intent = self.on_intent.clone();
        let (hint, action) = if is_default {
            ("Links from other apps open in Navi.", None)
        } else {
            (
                "Links from other apps open in another browser.",
                Some(
                    Button::new("make-default-browser")
                        .label("Make default")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| {
                            on_intent(Intent::MakeDefaultBrowser, window, cx)
                        }),
                ),
            )
        };
        Some(SettingRow::new(
            "Default browser",
            hint,
            div().children(action),
        ))
    }

    /// The version that runs, and how it is kept up to date.
    fn updates_card(&self, update: impl Fn(usize, &mut Window, &mut App) + 'static) -> AnyElement {
        let status = &self.updates;
        let on_intent = self.on_intent.clone();
        let action = match status {
            UpdateStatus::Ready(_) => Some(
                Button::new("restart-to-update")
                    .label("Restart now")
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| on_intent(Intent::RestartToUpdate, window, cx)),
            ),
            status if status.may_check() => Some(
                Button::new("check-for-updates")
                    .label("Check now")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| on_intent(Intent::CheckForUpdates, window, cx)),
            ),
            _ => None,
        };
        let mut rows = vec![
            SettingRow::new(
                format!("Navi {}", updater::Version::current()),
                status.says(),
                div().children(action),
            )
            .problem(status.problem()),
        ];
        if !matches!(status, UpdateStatus::Unavailable(_)) {
            rows.push(SettingRow::new(
                "Automatic updates",
                "Download updates and install them on the next start. Navi only asks GitHub \
                 for the version.",
                Switch::new("update-by-itself", self.settings.update_by_itself)
                    .on_change(move |on, window, cx| update(usize::from(on), window, cx)),
            ));
        }
        card(Group::new().title("Updates"), rows)
    }

    fn appearance(&self, cx: &App) -> Vec<AnyElement> {
        // In the colors of the theme in force, whichever mode is on.
        let (light, dark) = (
            cx.theme().palette(Mode::Light),
            cx.theme().palette(Mode::Dark),
        );
        let current = cx.theme().colors();
        let layout = self.settings.layout;
        let frame = self.settings.frame();
        let theme = Appearance::ALL
            .iter()
            .fold(
                Choices::new(
                    "theme",
                    position(&Appearance::ALL, self.settings.appearance),
                ),
                |choices, appearance| {
                    let picture = match appearance {
                        // Half of each: it is one or the other with the system.
                        Appearance::System => window_picture(light, dark, frame),
                        Appearance::Light => window_picture(light, light, frame),
                        Appearance::Dark => window_picture(dark, dark, frame),
                    };
                    choices.option(picture, appearance.label())
                },
            )
            .on_change(
                self.change(|settings, choice| settings.appearance = Appearance::ALL[choice]),
            );
        let layouts = Layout::ALL
            .iter()
            .fold(
                Choices::new("layout", position(&Layout::ALL, layout)),
                |choices, layout| {
                    let mut with = self.settings.clone();
                    with.layout = *layout;
                    choices.option(
                        window_picture(current, current, with.frame()),
                        layout.label(),
                    )
                },
            )
            .on_change(self.change(|settings, choice| settings.layout = Layout::ALL[choice]));
        let motion = Motion::ALL
            .iter()
            .fold(
                SegmentedControl::new("motion", position(&Motion::ALL, self.settings.motion)),
                |control, choice| control.option(choice.label()),
            )
            .shape(Shape::Rounded)
            .on_change(self.change(|settings, choice| settings.motion = Motion::ALL[choice]));
        let mut appearance_rows =
            vec![SettingRow::new("Theme", "Sites with a dark mode follow it.", theme).tall()];
        // Only mods give themes: without one, there is nothing to choose.
        if !self.themes.is_empty() {
            appearance_rows.push(SettingRow::new(
                "Colors",
                "Navi's colors, or a theme from your mods.",
                self.colors(),
            ));
        }
        appearance_rows.push(SettingRow::new(
            "Motion",
            "Reduced keeps fades and removes movement.",
            motion,
        ));
        let mut window_rows =
            vec![SettingRow::new("Layout", "Tabs in a sidebar or along the top.", layouts).tall()];
        // Without a sidebar the address is at the top already.
        if layout.has_sidebar() {
            let toggle = self.change(|settings, on| settings.address_on_top = on == 1);
            window_rows.push(SettingRow::new(
                "Address bar at the top",
                "Show the address above the page. Tabs stay in the sidebar.",
                Switch::new("address-on-top", self.settings.address_on_top)
                    .on_change(move |on, window, cx| toggle(usize::from(on), window, cx)),
            ));
        }
        vec![
            card(Group::new().title("Appearance"), appearance_rows),
            card(Group::new().title("Window"), window_rows),
        ]
    }

    /// The choice of the colors: the browser's own first, then each theme
    /// the mods give. A theme chosen that no mod gives any more is shown as
    /// the browser's own, which it has.
    fn colors(&self) -> Select {
        const OWN: &str = "Navi";
        let chosen = self
            .settings
            .theme
            .as_deref()
            .and_then(|name| self.themes.iter().position(|theme| theme == name))
            .map_or(0, |index| index + 1);
        let themes = self.themes.clone();
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        self.themes
            .iter()
            .fold(
                Select::new("colors", chosen, px(SELECT_WIDTH)).option(OWN),
                |select, theme| select.option(theme.clone()),
            )
            .on_change(move |choice, window, cx| {
                let mut changed = settings.clone();
                changed.theme = choice
                    .checked_sub(1)
                    .and_then(|index| themes.get(index))
                    .map(ToString::to_string);
                on_intent(Intent::ChangeSettings(changed), window, cx);
            })
    }

    /// The cards of the blocker: what it keeps out, what it refused, and
    /// the sites the user decided something for.
    fn blocking(&self) -> Vec<AnyElement> {
        let toggle = self.change(|settings, on| settings.blocking = on == 1);
        let mut rows = vec![SettingRow::new(
            "Block ads and trackers",
            "Blocked requests never leave your computer. Change it per site from the eye in \
             the address bar.",
            Switch::new("blocking", self.settings.blocking)
                .on_change(move |on, window, cx| toggle(usize::from(on), window, cx)),
        )];
        let mut cards = Vec::new();
        if self.settings.blocking {
            for category in Category::ALL {
                let place = position(&Category::ALL, category);
                let toggle = self.change(|settings, choice| {
                    // The choice names the category and what to do with it.
                    let category = Category::ALL[choice / 2];
                    settings.set_blocked(category, choice % 2 == 1);
                });
                rows.push(SettingRow::new(
                    category.label(),
                    category.hint(),
                    Switch::new(
                        ("blocked", place),
                        self.settings.blocked().contains(category),
                    )
                    .on_change(move |on, window, cx| {
                        toggle(place * 2 + usize::from(on), window, cx)
                    }),
                ));
            }
            let regions = Region::ALL
                .iter()
                .fold(
                    Select::new(
                        "blocking-region",
                        self.settings
                            .blocking_region
                            .map_or(0, |region| position(&Region::ALL, region) + 1),
                        px(SELECT_WIDTH),
                    )
                    .option("None"),
                    |select, region| select.option(region.label()),
                )
                .on_change(self.change(|settings, choice| {
                    settings.blocking_region =
                        choice.checked_sub(1).map(|place| Region::ALL[place]);
                }));
            rows.push(SettingRow::new(
                "Regional list",
                "Adds a filter list for sites in another language.",
                regions,
            ));
        }
        cards.push(card(
            Group::new()
                .title("Blocker")
                .description(self.blocking.summary()),
            rows,
        ));
        if self.settings.blocking {
            cards.push(self.refused());
        }
        let rules = self.settings.site_rules();
        if !rules.is_empty() {
            // A site is named by its place among them: the settings tell
            // them in the order they are shown.
            let block_again = Rc::new(self.change(|settings, place| {
                let site = settings
                    .site_rules()
                    .get(place)
                    .map(|(site, _)| site.to_string());
                if let Some(site) = site {
                    settings.forget_site(&site);
                }
            }));
            let rows = rules
                .into_iter()
                .enumerate()
                .map(|(place, (site, rule))| {
                    let block_again = block_again.clone();
                    let does = match rule {
                        SiteRule::Exempt => "Nothing blocked.".to_string(),
                        SiteRule::LetsThrough(these) => {
                            let names: Vec<&str> =
                                these.iter().map(|category| category.label()).collect();
                            format!("Allowed: {}.", names.join(", "))
                        }
                    };
                    SettingRow::new(
                        site.to_string(),
                        does,
                        Button::new(("block-again", place))
                            .label("Block again")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(move |_, window, cx| block_again(place, window, cx)),
                    )
                })
                .collect();
            cards.push(card(
                Group::new()
                    .title("Site exceptions")
                    .description("Sites with their own blocker rules."),
                rows,
            ));
        }
        cards
    }

    /// The card of what was refused: how much, of which kind, on which days
    /// and to whom.
    fn refused(&self) -> AnyElement {
        let ledger = &self.blocking.ledger;
        let clock = &self.blocking.clock;
        let all = ledger.all();
        let total = all.counts().total();
        let heading = |text: &'static str| {
            div()
                .text_size(px(tokens::TEXT_SM))
                .font_weight(FontWeight::MEDIUM)
                .child(text)
        };
        let description = match ledger.since() {
            Some(since) => format!(
                "Counted here since {}: who was refused, never where you were.",
                clock.date(since)
            ),
            None => format!(
                "Nothing was refused yet. What is kept out is counted here: {}.",
                kept_out(&self.settings)
            ),
        };
        let card = Group::new().title("Refused").description(description);
        if total == 0 {
            return card.into_any_element();
        }
        let today = clock.today();
        let days = ledger
            .last_days(today, DAYS_DRAWN)
            .into_iter()
            .map(|(day, counts)| {
                let date = if day == today {
                    "Today".to_string()
                } else {
                    clock.date(day)
                };
                (SharedString::from(date), counts)
            })
            .collect();
        let hosts = all
            .top_hosts(HOSTS_NAMED)
            .into_iter()
            .map(|(host, count)| (SharedString::from(host.to_string()), count))
            .collect();
        let forget = {
            let on_intent = self.on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::AskToForget(Forgetting::BlockingCounts), window, cx)
            }
        };
        let block = || div().flex().flex_col().gap(px(tokens::SPACE_3));
        card.child(
            CardBody::new().divided(true).child(
                block()
                    .child(Total::new(total))
                    .child(Shares::new(all.counts()))
                    .child(Legend::new(all.counts())),
            ),
        )
        .child(
            CardBody::new().divided(true).child(
                block()
                    .child(heading("The last 30 days"))
                    .child(Days::new(days)),
            ),
        )
        .child(
            CardBody::new().divided(true).child(
                block()
                    .child(heading("Refused most"))
                    .child(Hosts::new(hosts)),
            ),
        )
        .child(SettingRow::new(
            "Start counting over",
            "Forget what was counted. Nothing else changes.",
            Button::new("forget-blocking-counts")
                .label("Start over")
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(forget),
        ))
        .into_any_element()
    }

    /// The card of the permissions: what the user decided for each site,
    /// and the buttons that have it forgotten.
    fn permissions(&self) -> AnyElement {
        let card_of =
            |description: &'static str| Group::new().title("Permissions").description(description);
        // As the card of what was refused: with nothing to list, its header
        // says so.
        if self.decided.is_empty() {
            return card_of("No site has asked yet.").into_any_element();
        }
        let mut rows: Vec<SettingRow> = self
            .decided
            .iter()
            .enumerate()
            .map(|(place, decided)| {
                let (site, on_intent) = (decided.site.to_string(), self.on_intent.clone());
                SettingRow::new(
                    decided.site.clone(),
                    decided.decisions.clone(),
                    Button::new(("forget-permissions", place))
                        .label("Forget")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| {
                            on_intent(Intent::ForgetPermissions(site.clone()), window, cx)
                        }),
                )
            })
            .collect();
        let on_intent = self.on_intent.clone();
        rows.push(SettingRow::new(
            "Reset all",
            "Every site asks again.",
            Button::new("forget-all-permissions")
                .label("Forget all")
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(move |_, window, cx| {
                    on_intent(Intent::AskToForget(Forgetting::Decisions), window, cx)
                }),
        ));
        card(card_of("What you allowed or blocked for each site."), rows)
    }

    /// The card of the app links: the schemes the user has opened without
    /// asking, and the buttons that have each asked about again.
    fn app_links(&self) -> AnyElement {
        let card_of =
            |description: &'static str| Group::new().title("App links").description(description);
        // As the card of the permissions: with nothing to list, its header
        // says so.
        if self.settings.always_opened().next().is_none() {
            return card_of("Links ask before opening an app.").into_any_element();
        }
        // A scheme is named by its place among them: the settings tell
        // them in the order they are shown.
        let ask_again = Rc::new(self.change(|settings, place| {
            let scheme = settings.always_opened().nth(place).map(str::to_string);
            if let Some(scheme) = scheme {
                settings.set_always_opens(&scheme, false);
            }
        }));
        let rows = self
            .settings
            .always_opened()
            .enumerate()
            .map(|(place, scheme)| {
                let ask_again = ask_again.clone();
                SettingRow::new(
                    format!("{scheme} links"),
                    "Opens its app without asking.",
                    Button::new(("ask-for-app-links", place))
                        .label("Ask again")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| ask_again(place, window, cx)),
                )
            })
            .collect();
        card(card_of("Links that open their app without asking."), rows)
    }

    /// The row of the downloads: how many are remembered, and the button
    /// that has them forgotten, as the panel of the downloads does.
    fn downloads(&self) -> SettingRow {
        let remembered = self.downloads_remembered;
        let on_intent = self.on_intent.clone();
        SettingRow::new(
            "Downloads",
            match remembered {
                0 => "No downloads yet.".to_string(),
                1 => "1 download in the list. Clearing it keeps the file.".to_string(),
                downloads => {
                    format!("{downloads} downloads in the list. Clearing it keeps the files.")
                }
            },
            Button::new("forget-downloads")
                .label("Clear list")
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .disabled(remembered == 0)
                .on_click(move |_, window, cx| {
                    on_intent(Intent::AskToForget(Forgetting::Downloads), window, cx)
                }),
        )
    }

    /// The card of the cookies: whether a site has its own while it is only
    /// a part of another site's page.
    fn cookies(&self) -> AnyElement {
        let toggle = self.change(|settings, on| settings.block_third_party_cookies = on == 1);
        card(
            Group::new().title("Cookies"),
            vec![SettingRow::new(
                "Block third-party cookies",
                "Stops embedded ads, frames and buttons from following you across sites. \
                 Turn it off if a sign-in inside a page fails.",
                Switch::new(
                    "block-third-party-cookies",
                    self.settings.block_third_party_cookies,
                )
                .on_change(move |on, window, cx| toggle(usize::from(on), window, cx)),
            )],
        )
    }

    /// The card of how sites are reached: whether a site without HTTPS
    /// loads, and where the names of sites are looked up, through the
    /// network's name servers or always through one server, over HTTPS. A
    /// server the user names by its address is taken once it is one.
    fn connections(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        /// The place of "Another server" among the choices, after the
        /// automatic one and the named servers.
        const OTHER: usize = DnsServer::NAMED.len() + 1;
        let chosen = self.settings.secure_dns.clone();
        let picking_other = window.use_keyed_state("secure-dns-picking-other", cx, |_, _| false);
        let problem = window.use_keyed_state("secure-dns-problem", cx, |_, _| None::<&'static str>);
        let field = window.use_keyed_state("secure-dns-server", cx, {
            let chosen = chosen.clone();
            move |window, cx| {
                let mut field =
                    TextField::new(window, cx).placeholder("https://dns.example/dns-query");
                if let Some(DnsServer::Other(template)) = chosen.server() {
                    field.set_text(template.clone(), cx);
                }
                field
            }
        });
        let other = matches!(chosen.server(), Some(DnsServer::Other(_)));
        let picking = *picking_other.read(cx) || other;
        let selected = match chosen.server() {
            _ if picking => OTHER,
            None => 0,
            Some(server) => 1 + position(&DnsServer::NAMED, server.clone()),
        };
        let pick = self.change(|settings, choice| {
            settings.secure_dns = match choice {
                0 => SecureDns::Automatic,
                named => SecureDns::Server(DnsServer::NAMED[named - 1].clone()),
            }
        });
        let select = std::iter::once("Automatic")
            .chain(DnsServer::NAMED.iter().map(DnsServer::label))
            .chain(std::iter::once("Another server"))
            .fold(
                Select::new("secure-dns", selected, px(SELECT_WIDTH)),
                |select, label| select.option(label.to_string()),
            )
            .on_change({
                let picking_other = picking_other.clone();
                move |choice, window, cx| {
                    let to = choice == OTHER;
                    picking_other.update(cx, |picking, cx| {
                        *picking = to;
                        cx.notify();
                    });
                    if !to {
                        pick(choice, window, cx);
                    }
                }
            });
        let hint = match chosen.server() {
            _ if picking && !other => {
                "Enter the server's address below, then select Use.".to_string()
            }
            None => "Uses your network's DNS, encrypted when it can be. When it can't, your \
                     network sees the sites you visit."
                .to_string(),
            Some(server) => {
                let name = match server {
                    DnsServer::Other(_) => "That server",
                    named => named.label(),
                };
                format!(
                    "Hides the sites you visit from your network. {name} sees them. If it's \
                     unreachable, pages don't load."
                )
            }
        };
        let keep = self.change(|settings, on| settings.keep_to_https = on == 1);
        let mut rows = vec![
            SettingRow::new(
                "Always use HTTPS",
                "Asks before loading a site without HTTPS. Devices on your network load anyway.",
                Switch::new("keep-to-https", self.settings.keep_to_https)
                    .on_change(move |on, window, cx| keep(usize::from(on), window, cx)),
            ),
            SettingRow::new("Secure DNS", hint, select),
        ];
        if picking {
            let settings = self.settings.clone();
            let on_intent = self.on_intent.clone();
            let use_it = {
                let (field, problem) = (field.clone(), problem.clone());
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let typed = field.read(cx).text().to_string();
                    match DnsServer::other(&typed) {
                        Ok(server) => {
                            problem.update(cx, |problem, cx| {
                                *problem = None;
                                cx.notify();
                            });
                            let mut changed = settings.clone();
                            changed.secure_dns = SecureDns::Server(server);
                            on_intent(Intent::ChangeSettings(changed), window, cx);
                        }
                        Err(not) => problem.update(cx, |problem, cx| {
                            *problem = Some(not.message());
                            cx.notify();
                        }),
                    }
                }
            };
            rows.push(
                SettingRow::new(
                    "Server address",
                    "The DNS-over-HTTPS address from the server's website.",
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_2))
                        .child(
                            div()
                                .w(px(260.))
                                .child(InputGroup::new("secure-dns-server", field.clone())),
                        )
                        .child(
                            Button::new("secure-dns-use")
                                .label("Use")
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .on_click(use_it),
                        ),
                )
                .problem(*problem.read(cx))
                .tall(),
            );
        }
        card(Group::new().title("Connections"), rows)
    }

    fn privacy(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let remembered = self.pages_remembered;
        let confirming = window.use_keyed_state("confirming-clear-history", cx, |_, _| false);
        let is_confirming = *confirming.read(cx);
        let confirm = |to: bool| {
            let confirming = confirming.clone();
            move |cx: &mut App| {
                confirming.update(cx, |confirming, cx| {
                    *confirming = to;
                    cx.notify();
                })
            }
        };
        let show_history = {
            let on_intent = self.on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(Command::ShowHistory), window, cx)
            }
        };
        let dialog = AlertDialog::new("confirm-clear-history", is_confirming)
            .title("Clear history?")
            .description(history_page::clearing_does(remembered))
            .action("Clear history")
            .danger()
            .on_cancel({
                let close = confirm(false);
                move |_, cx| close(cx)
            })
            .on_action({
                let (close, on_intent) = (confirm(false), self.on_intent.clone());
                move |window, cx| {
                    close(cx);
                    on_intent(Intent::ClearHistory, window, cx);
                }
            });
        let mut cards = self.blocking();
        cards.extend([
            self.cookies(),
            self.connections(window, cx),
            self.permissions(),
            self.app_links(),
            // What the browser keeps of where you went, on this computer
            // only. Clearing is the one red-edged button: the filled red is
            // kept for the dialog, where it is decided.
            card(
                Group::new()
                    .title("Browsing data")
                    .description("Kept on this computer only.")
                    .child(dialog),
                vec![
                    SettingRow::new(
                        "History",
                        match remembered {
                            0 => "No pages yet.".to_string(),
                            1 => "1 page, used to complete addresses.".to_string(),
                            pages => format!("{pages} pages, used to complete addresses."),
                        },
                        Button::new("show-history")
                            .label("Show")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(show_history),
                    ),
                    self.downloads(),
                    SettingRow::new(
                        "Clear history",
                        "Removes every visited page. Tabs, cookies and site data stay.",
                        Button::new("clear-history")
                            .label("Clear history")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .variant(ButtonVariant::DangerOutline)
                            .disabled(remembered == 0)
                            .on_click({
                                let open = confirm(true);
                                move |_, _, cx| open(cx)
                            }),
                    ),
                ],
            ),
        ]);
        cards
    }

    /// The mods: the user's, with the folder they are in, then the ones
    /// the browser comes with. Each is turned on or off here, and says what
    /// it adds, and what is wrong with its file when something is.
    fn mods(&self) -> Vec<AnyElement> {
        let row = |place: usize, one: &Mod| {
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            let id = one.id().to_string();
            let switch =
                Switch::new(("mod-on", place), one.is_on()).on_change(move |on, window, cx| {
                    let mut changed = settings.clone();
                    changed.set_mod_on(&id, on);
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                });
            let control = match one.origin() {
                Origin::User => switch.into_any_element(),
                // One the browser comes with is changed in a copy of it.
                Origin::Shipped => {
                    let (id, on_intent) = (one.id().to_string(), self.on_intent.clone());
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_3))
                        .child(
                            Button::new(("copy-mod", place))
                                .label("Copy to change")
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .on_click(move |_, window, cx| {
                                    on_intent(Intent::CopyShippedMod(id.clone()), window, cx)
                                }),
                        )
                        .child(switch)
                        .into_any_element()
                }
            };
            let problem = match one.problem() {
                Some(problem) => Some(format!("Its mod.json is not followed: {problem}")),
                None => profile_mods::stopped_said(&self.stopped_views, one, false),
            };
            SettingRow::new(one.name().to_string(), mod_hint(one), control).problem(problem)
        };
        let rows_of = |origin: Origin| -> Vec<SettingRow> {
            self.mods
                .iter()
                .enumerate()
                .filter(|(_, one)| one.origin() == origin)
                .map(|(place, one)| row(place, one))
                .collect()
        };

        let mut yours = rows_of(Origin::User);
        let none_yet = yours.is_empty();
        let on_intent = self.on_intent.clone();
        yours.push(SettingRow::new(
            "Mods folder",
            "Each mod is a folder here with a mod.json in it. What you change is followed when \
             you come back to the browser.",
            Button::new("open-mods-folder")
                .label("Open folder")
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(move |_, window, cx| on_intent(Intent::OpenModsFolder, window, cx)),
        ));
        vec![
            card(
                Group::new().title("Your mods").description(if none_yet {
                    "None yet. A mod adds search engines, tracking parameters to take out of \
                     links, keys, or a view in the sidebar."
                } else {
                    "What you added to the browser, or changed about it."
                }),
                yours,
            ),
            card(
                Group::new()
                    .title("Shipped with Navi")
                    .description("Part of the browser, and written as any mod is."),
                rows_of(Origin::Shipped),
            ),
        ]
    }

    /// The passwords: a view of its own, which keeps what the user is
    /// doing there (a search, a login being changed) from one drawing to
    /// the next.
    fn passwords_section(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let Some(passwords) = self.passwords.clone() else {
            return Vec::new();
        };
        let view = window.use_keyed_state("passwords-settings", cx, |window, cx| {
            PasswordsSettings::new(passwords, window, cx)
        });
        let (settings, on_intent) = (&self.settings, self.on_intent.clone());
        view.update(cx, |view, _| view.follow(settings, on_intent));
        vec![view.into_any_element()]
    }
}

impl RenderOnce for SettingsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let section = self.section;
        let on_intent = self.on_intent.clone();
        let cards = match section {
            Section::General => self.general(),
            Section::Appearance => self.appearance(cx),
            Section::Privacy => self.privacy(window, cx),
            Section::Passwords => self.passwords_section(window, cx),
            Section::Mods => self.mods(),
            Section::Shortcuts => shortcuts::section(
                &self.settings,
                &self.base_keymap,
                &self.keymap,
                self.on_intent.clone(),
                window,
                cx,
            ),
        };
        let colors = cx.theme().colors();

        // The sections, as the sidebar lists tabs: the one shown filled.
        let mut sections = GlideList::new("settings-sections", px(sidebar::ROW_HEIGHT))
            .gap(px(sidebar::ROW_GAP))
            .radius(px(sidebar::ROW_RADIUS));
        for (place, shown) in Section::ALL.into_iter().enumerate() {
            let on_intent = on_intent.clone();
            let chosen = shown == section;
            sections = sections.row(
                ("settings-section", place),
                div()
                    .id(("settings-section-row", place))
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .h_full()
                    .px(px(tokens::SPACE_2))
                    .rounded(px(sidebar::ROW_RADIUS))
                    .font_weight(FontWeight::MEDIUM)
                    .when(chosen, |row| row.bg(colors.hover_2))
                    .text_color(if chosen { colors.ink } else { colors.ink_2 })
                    .child(Icon::new(shown.icon()).size(px(16.)).color(if chosen {
                        colors.ink
                    } else {
                        colors.ink_3
                    }))
                    .child(shown.label())
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::ShowSettingsSection(shown), window, cx)
                    }),
            );
        }

        // The section list stays where it is; the cards beside it scroll.
        div()
            .flex()
            .justify_center()
            .size_full()
            .bg(colors.page)
            .text_size(px(tokens::TEXT_MD))
            .child(
                div()
                    .flex()
                    .gap(px(GUTTER))
                    .w(px(SECTIONS_WIDTH + GUTTER + COLUMN_WIDTH))
                    .max_w_full()
                    .h_full()
                    .px(px(tokens::SPACE_6))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .w(px(SECTIONS_WIDTH))
                            .pt(px(TOP))
                            .gap(px(tokens::SPACE_4))
                            .child(
                                div()
                                    .h(px(TITLE_HEIGHT))
                                    .text_size(px(tokens::TEXT_XL))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Settings"),
                            )
                            .child(sections),
                    )
                    .child(
                        div()
                            .id("settings-cards")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(tokens::SPACE_4))
                                    // The first card stands level with the
                                    // first section.
                                    .pt(px(TOP + TITLE_HEIGHT + tokens::SPACE_4))
                                    .pb(px(48.))
                                    .children(cards),
                            ),
                    ),
            )
    }
}

/// What turning the search suggestions on does, with `engine` the one
/// chosen: what is sent to it and when, said before anything is.
fn suggestions_hint(engine: &SearchEngine) -> String {
    let name = &engine.name;
    if engine.suggests() {
        format!(
            "Sends what you type to {name}, or to a bang's site. Addresses and private tabs \
             are never sent."
        )
    } else {
        format!("{name} doesn't offer suggestions.")
    }
}

/// What a mod is and adds, in the words under its name.
fn mod_hint(one: &Mod) -> String {
    let adds = one.adds();
    let counted = |count: usize, one: &str, many: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        count => Some(format!("{count} {many}")),
    };
    let parts: Vec<String> = [
        counted(adds.search().len(), "search engine", "search engines"),
        counted(
            adds.tracking().len(),
            "tracking parameter",
            "tracking parameters",
        ),
        counted(adds.keys(), "key", "keys"),
        counted(adds.themes().len(), "theme", "themes"),
        counted(
            adds.scripted_sites().count(),
            "script for a site",
            "scripts for sites",
        ),
        counted(
            adds.styled_sites().count(),
            "style for a site",
            "styles for sites",
        ),
    ]
    .into_iter()
    .flatten()
    .chain(
        adds.view(ViewPlace::Sidebar)
            .map(|_| "a view in the sidebar".to_string()),
    )
    .chain(
        adds.view(ViewPlace::NewTab)
            .map(|_| "a view in the new tab page".to_string()),
    )
    .collect();
    let added = match parts.as_slice() {
        [] => "Adds nothing.".to_string(),
        [one] => format!("Adds {one}."),
        [first @ .., last] => format!("Adds {} and {last}.", first.join(", ")),
    };
    let mut hint = String::new();
    if !one.description().is_empty() {
        hint.push_str(one.description());
        hint.push(' ');
    }
    hint.push_str(&added);
    // A copy of a shipped mod: the user sees which one it replaced.
    if one.origin() == Origin::User && Mods::shipped_manifest(one.id()).is_some() {
        hint.push_str(" It stands in place of the one shipped with Navi.");
    }
    hint
}

/// What the choice of languages is between, naming the languages the
/// system lists, as `system` writes them.
fn languages_hint(system: &[String]) -> String {
    format!(
        "Sent to sites and used for spelling: {}. English only tells sites less about you. \
         Applies after a restart.",
        system.join(", ")
    )
}

/// Where `choice` is among `choices`.
fn position<T: PartialEq>(choices: &[T], choice: T) -> usize {
    choices
        .iter()
        .position(|candidate| *candidate == choice)
        .unwrap_or(0)
}

/// `card` with a row for each setting, a line between them.
fn card(card: Group, rows: Vec<SettingRow>) -> AnyElement {
    let last = rows.len().saturating_sub(1);
    card.children(
        rows.into_iter()
            .enumerate()
            .map(|(place, row)| row.divided(place < last)),
    )
    .into_any_element()
}
