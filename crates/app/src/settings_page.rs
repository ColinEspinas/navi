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

mod ai_tools;
pub(crate) mod choices;
mod claude_helpers;
mod finding;
mod group;
mod saved;
mod search;
mod shortcuts;
mod translation;

use crate::{
    blocking::{Blocking, Status},
    built_in_page,
    profile_mods::StoppedViews,
    setting_row::SettingRow,
    shell::{Forgetting, Intent, IntentHandler},
    sidebar, site_panel,
    updating::Status as UpdateStatus,
};
use browser_core::{
    Command, Keymap, Permissions, Settings,
    address::{Search, SearchEngine},
    archive::ArchiveAfter,
    blocking::{Category, Region, SiteRule},
    calendar::Clock,
    dns::{DnsServer, SecureDns},
    layouts::{Arranged, Availability, OptionKind, OptionValue, WindowLayout},
    links_from_apps::LinksFromApps,
    mods::Mods,
    recent_tabs::CtrlTab,
    settings::{Appearance, Languages, Motion, Tint},
    site_settings::{SiteChoices, SiteSettings},
    sleep::SleepAfter,
};
use choices::{Choices, window_picture};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Collapsible, GlideList, Icon, IconName,
    InputGroup, Mode, ScrollArea, SegmentedControl, Select, Shape, Switch, Tabs, TextField, tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, canvas, div, prelude::FluentBuilder as _, px,
};
use group::Group;

pub use ai_tools::AiTools;
pub use search::EngineIcons;
use std::{rc::Rc, sync::Arc};
pub use translation::TranslationReport;

const SELECT_WIDTH: f32 = 176.;
/// The list of sections, as wide as the sidebar's rows need for their names.
const SECTIONS_WIDTH: f32 = 184.;
/// The column of cards: as wide as those of the other pages of the
/// browser's own, the list of sections beside it.
const COLUMN_WIDTH: f32 = built_in_page::CONTENT_WIDTH;
/// The room above the page's title.
const TOP: f32 = 32.;
const TITLE_HEIGHT: f32 = 28.;
/// How far under the top of the page the first card stands: level with
/// the first section of the list, under the title.
const FIRST_CARD: f32 = TOP + TITLE_HEIGHT + tokens::SPACE_4;
/// Between the list of sections and the cards.
const GUTTER: f32 = 2. * tokens::SPACE_4;
/// The narrowest the cards read well at: a page narrower than the section
/// list, the gutter and this sets the list above the cards.
const LEAST_CARDS: f32 = 400.;
/// What the settings are sorted by. Each section is at an address of its
/// own, which the tab of the settings is on.
pub use browser_core::settings_sections::Section;
pub use finding::{PageScroll, SettingsScroll, section_icon};

/// Where blocking stands, as the settings tell it.
pub struct BlockingReport {
    status: Status,
    /// When the lists were fetched, in the user's words.
    fetched: Option<SharedString>,
    /// The names of the lists followed.
    lists: Vec<&'static str>,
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
    /// The section on show: the one the address of its tab names.
    section: Section,
    /// Where the cards are scrolled. The shell keeps it: the page is drawn
    /// anew each time, and is found as it was left.
    scroll: PageScroll,
    settings: Settings,
    /// The sites the mods have the command bar search.
    search: Search,
    /// The icons known of those sites.
    engine_icons: EngineIcons,
    /// Why the views of mods stopped.
    stopped_views: StoppedViews,
    /// The names of the themes the mods give.
    themes: Vec<SharedString>,
    /// The layouts of the window the mods give, each as it would be with
    /// the values the user gave its options.
    layouts: Vec<(Arc<WindowLayout>, Arranged)>,
    /// Which of them the window has.
    layout: usize,
    pages_remembered: usize,
    /// How many downloads that have ended are in the list.
    downloads_remembered: usize,
    /// Where keeping the browser up to date is.
    updates: UpdateStatus,
    /// Whether Navi is the system's browser; `None` where it cannot be told.
    default_browser: Option<bool>,
    blocking: BlockingReport,
    /// The sites with settings of their own, in the order of the
    /// alphabet.
    decided: Vec<Decided>,
    permissions: Permissions,
    /// The keys in force, and the ones before the user's changes.
    keymap: Keymap,
    base_keymap: Keymap,
    /// What is said of the AI tools that may control the browser.
    ai_tools: AiTools,
    /// The models kept for translating pages.
    translations: TranslationReport,
    on_intent: IntentHandler,
}

/// The row that says which blocks of the layout are hidden, and the mod
/// each needs, when there are any.
fn missing_row(arranged: &Arranged) -> Option<SettingRow> {
    if arranged.missing.is_empty() {
        return None;
    }
    let lines: Vec<String> = arranged
        .missing
        .iter()
        .map(|missing| {
            let why = match missing.why {
                Availability::NotInstalled => "isn't installed",
                Availability::Off => "is off",
                Availability::NoView => "has no view by that name",
                Availability::Shown => "is there",
            };
            format!(
                "\u{201c}{}\u{201d} needs the mod {}, which {why}.",
                missing.block, missing.id
            )
        })
        .collect();
    Some(SettingRow::new(
        "Hidden blocks",
        lines.join(" "),
        Icon::new(IconName::WarningCircle).size(px(16.)),
    ))
}

/// What the user chose for one site with settings of its own.
struct Decided {
    site: SharedString,
    /// Each permission with its decision, and what else differs from the
    /// defaults, in one line.
    decisions: SharedString,
    choices: SiteChoices,
}

/// The sites with settings of their own: permissions decided, or other
/// choices than the defaults, in the order of the alphabet.
fn decided(permissions: &Permissions, sites: &SiteSettings) -> Vec<Decided> {
    let mut named: Vec<&str> = permissions.sites().chain(sites.sites()).collect();
    named.sort_unstable();
    named.dedup();
    named
        .into_iter()
        .map(|site| {
            let choices = sites.choices(site);
            let said: Vec<String> = [permissions.summary(site), choices.summary()]
                .into_iter()
                .filter(|said| !said.is_empty())
                .collect();
            Decided {
                site: site.to_string().into(),
                decisions: said.join(" · ").into(),
                choices,
            }
        })
        .collect()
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
        let chosen = mods.layout(&settings.layout);
        let layouts: Vec<_> = mods
            .layouts()
            .into_iter()
            .map(|layout| {
                let arranged = mods.arrange(layout.id(), &settings.layout_values(&layout));
                (layout, arranged)
            })
            .collect();
        Self {
            section,
            scroll: PageScroll::default(),
            settings: settings.clone(),
            search: mods.search_of(settings),
            engine_icons: EngineIcons::new(),
            layout: layouts
                .iter()
                .position(|(layout, _)| layout.id() == chosen.id())
                .unwrap_or(0),
            layouts,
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
            decided: decided(permissions, &SiteSettings::default()),
            permissions: permissions.clone(),
            keymap: keymap.clone(),
            base_keymap: keymap.clone(),
            ai_tools: AiTools::default(),
            translations: TranslationReport::default(),
            on_intent,
        }
    }

    /// Says where the cards are scrolled, and the card to bring into view.
    pub fn scroll(mut self, scroll: PageScroll) -> Self {
        self.scroll = scroll;
        self
    }

    /// Says what the user chose for sites beyond their permissions: those
    /// sites are listed with the others.
    pub fn site_settings(mut self, sites: &SiteSettings) -> Self {
        self.decided = decided(&self.permissions, sites);
        self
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

    /// Says how AI tools reach the browser now.
    pub fn ai_tools(mut self, ai_tools: AiTools) -> Self {
        self.ai_tools = ai_tools;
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
        let update = self.change(|settings, on| settings.update_by_itself = on == 1);
        let picture = self.change(|settings, on| settings.picture_in_picture_on_leave = on == 1);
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
        let ctrl_tab = CtrlTab::ALL
            .iter()
            .fold(
                Select::new(
                    "ctrl-tab",
                    position(&CtrlTab::ALL, self.settings.ctrl_tab),
                    px(SELECT_WIDTH),
                ),
                |select, choice| select.option(choice.label()),
            )
            .on_change(self.change(|settings, choice| settings.ctrl_tab = CtrlTab::ALL[choice]));
        let links =
            LinksFromApps::ALL
                .iter()
                .fold(
                    Select::new(
                        "links-from-apps",
                        position(&LinksFromApps::ALL, self.settings.links_from_apps),
                        px(SELECT_WIDTH),
                    ),
                    |select, choice| select.option(choice.label()),
                )
                .on_change(self.change(|settings, choice| {
                    settings.links_from_apps = LinksFromApps::ALL[choice]
                }));
        let archive = ArchiveAfter::ALL
            .iter()
            .fold(
                Select::new(
                    "archive-tabs-after",
                    position(&ArchiveAfter::ALL, self.settings.archive_tabs_after),
                    px(SELECT_WIDTH),
                ),
                |select, after| select.option(after.label()),
            )
            .on_change(self.change(|settings, choice| {
                settings.archive_tabs_after = ArchiveAfter::ALL[choice]
            }));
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
                .chain([
                    SettingRow::new(
                        "Links from other apps open in",
                        "A small window shows just the page, to read and close or to \
                         open in your space. Sites a space claims always open there.",
                        links,
                    ),
                    self.import_row(),
                ])
                .collect(),
            ),
            card(
                Group::new().title("Tabs"),
                vec![
                    SettingRow::new(
                        "Put tabs to sleep",
                        "Unload tabs you haven't used for this long. Tabs playing sound, \
                         downloading or holding typed text stay loaded, and so do sites you \
                         keep awake.",
                        sleep,
                    ),
                    SettingRow::new(
                        ctrl_tab_label(),
                        "Hold the keys to go further back through your recent tabs.",
                        ctrl_tab,
                    ),
                    SettingRow::new(
                        "Picture in picture on leave",
                        "When you leave a tab playing a video, keep the video in a small \
                         window. It comes back when you return.",
                        Switch::new(
                            "picture-in-picture-on-leave",
                            self.settings.picture_in_picture_on_leave,
                        )
                        .on_change(move |on, window, cx| picture(usize::from(on), window, cx)),
                    ),
                    SettingRow::new(
                        "Archive tabs after",
                        "Close tabs you haven't used for this long. Find them in Archived \
                         tabs. Pinned tabs and favorites stay.",
                        archive,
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
            self.translation_card(),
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

    /// The way to bring what another browser has.
    fn import_row(&self) -> SettingRow {
        let on_intent = self.on_intent.clone();
        SettingRow::new(
            "Import from another browser",
            "Spaces, favorites, pinned tabs, bookmarks and history from Arc, Chrome, Firefox and others.",
            Button::new("import-from-browser")
                .label("Import")
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(move |_, window, cx| {
                    on_intent(Intent::Run(Command::ImportFromBrowser), window, cx)
                }),
        )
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
        let on_intent = self.on_intent.clone();
        let whats_new = Button::new("whats-new")
            .label("What's new")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .shape(Shape::Rounded)
            .on_click(move |_, window, cx| {
                on_intent(Intent::Run(Command::ShowWhatsNew), window, cx)
            });
        let mut rows = vec![
            SettingRow::new(
                format!("Navi {}", updater::Version::current()),
                status.says(),
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(whats_new)
                    .children(action),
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
        let (layout, arranged) = &self.layouts[self.layout];
        let frame = arranged.frame;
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
        let ids: Vec<String> = self
            .layouts
            .iter()
            .map(|(layout, _)| layout.id().to_string())
            .collect();
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let layouts = self
            .layouts
            .iter()
            .fold(
                Choices::new("layout", self.layout),
                |choices, (layout, arranged)| {
                    choices.option(
                        window_picture(current, current, arranged.frame),
                        layout.name().to_string(),
                    )
                },
            )
            .on_change(move |choice, window, cx| {
                let mut changed = settings.clone();
                if let Some(id) = ids.get(choice) {
                    changed.layout = id.clone();
                }
                on_intent(Intent::ChangeSettings(changed), window, cx);
            });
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
        appearance_rows.extend(self.translucent_window(arranged, cx));
        let described = match layout.description() {
            "" => "Tabs in a sidebar or along the top. Mods can add more.",
            description => description,
        };
        let mut window_rows =
            vec![SettingRow::new("Layout", described.to_string(), layouts).tall()];
        // The options of the layout chosen, under it.
        window_rows.extend(
            layout
                .options()
                .iter()
                .map(|option| self.layout_option(layout, arranged, option)),
        );
        if let Some(row) = missing_row(arranged) {
            window_rows.push(row);
        }
        vec![
            card(Group::new().title("Appearance"), appearance_rows),
            card(Group::new().title("Window"), window_rows),
        ]
    }

    /// The switch of the translucent window, as it is with the layout chosen,
    /// and the tint over it while it is on. No row where the system has
    /// nothing to show through.
    fn translucent_window(&self, arranged: &Arranged, cx: &App) -> Vec<SettingRow> {
        if !cfg!(any(windows, target_os = "macos")) {
            return Vec::new();
        }
        let on = self.settings.is_translucent(arranged.look.material);
        let reduced = crate::material::reduced(cx);
        let hint = if on && reduced && cfg!(windows) {
            "Solid while Transparency effects are off in the Windows settings."
        } else if on && reduced {
            "Solid while Reduce transparency is on in System Settings, Accessibility."
        } else if on && cfg!(windows) && !crate::material::blurred(cx) {
            "Needs Windows 11 22H2 or later."
        } else {
            "What is behind the window shows through, blurred, around the page."
        };
        let switch = self.change(|settings, on| settings.translucent = Some(on == 1));
        let mut rows = vec![SettingRow::new(
            "Translucent window",
            hint,
            Switch::new("translucent", on)
                .disabled(on && reduced)
                .on_change(move |on, window, cx| switch(usize::from(on), window, cx)),
        )];
        if on && !reduced {
            let tint = Tint::ALL
                .iter()
                .fold(
                    SegmentedControl::new("tint", position(&Tint::ALL, self.settings.tint)),
                    |control, choice| control.option(choice.label()),
                )
                .shape(Shape::Rounded)
                .on_change(self.change(|settings, choice| settings.tint = Tint::ALL[choice]));
            rows.push(SettingRow::new(
                "Tint",
                "How much of the theme's color covers it.",
                tint,
            ));
        }
        rows
    }

    /// The row of an option of the layout chosen: a switch, a few choices
    /// side by side, or more in a list.
    fn layout_option(
        &self,
        layout: &Arc<WindowLayout>,
        arranged: &Arranged,
        option: &browser_core::layouts::LayoutOption,
    ) -> SettingRow {
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let (layout, key) = (layout.clone(), option.key.clone());
        let set = move |value: OptionValue, window: &mut Window, cx: &mut App| {
            let mut changed = settings.clone();
            changed.set_layout_option(&layout, &key, value);
            on_intent(Intent::ChangeSettings(changed), window, cx);
        };
        let value = arranged.options.get(&option.key);
        let id = SharedString::from(format!("layout-option-{}", option.key));
        let control = match &option.kind {
            OptionKind::Switch { .. } => {
                let on = value == Some(&OptionValue::Switch(true));
                Switch::new(id, on)
                    .on_change(move |on, window, cx| set(OptionValue::Switch(on), window, cx))
                    .into_any_element()
            }
            OptionKind::Choice { choices, .. } => {
                let chosen = choices
                    .iter()
                    .position(|choice| Some(&OptionValue::Choice(choice.value.clone())) == value)
                    .unwrap_or(0);
                let values: Vec<String> =
                    choices.iter().map(|choice| choice.value.clone()).collect();
                let choose = move |at: usize, window: &mut Window, cx: &mut App| {
                    if let Some(value) = values.get(at) {
                        set(OptionValue::Choice(value.clone()), window, cx);
                    }
                };
                // Side by side while they fit, in a list past that.
                if choices.len() <= 3 {
                    choices
                        .iter()
                        .fold(SegmentedControl::new(id, chosen), |control, choice| {
                            control.option(choice.label.clone())
                        })
                        .shape(Shape::Rounded)
                        .on_change(choose)
                        .into_any_element()
                } else {
                    choices
                        .iter()
                        .fold(
                            Select::new(id, chosen, px(SELECT_WIDTH)),
                            |select, choice| select.option(choice.label.clone()),
                        )
                        .on_change(choose)
                        .into_any_element()
                }
            }
        };
        SettingRow::new(option.label.clone(), option.description.clone(), control)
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
            let on_intent = self.on_intent.clone();
            cards.push(card(
                Group::new().title("Privacy report"),
                vec![SettingRow::new(
                    "What was blocked",
                    "Counts by kind and day, and the sites blocked most.",
                    Button::new("open-privacy-report")
                        .label("Open")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| {
                            on_intent(Intent::Run(Command::ShowPrivacyReport), window, cx)
                        }),
                )],
            ));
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

    /// The card of the sites' settings: each site with settings of its
    /// own, which unfolds to change them or reset them, and the button
    /// that resets them all.
    fn permissions(&self, cx: &App) -> AnyElement {
        let card_of = |description: &'static str| {
            Group::new().title("Site settings").description(description)
        };
        // As the card of what was refused: with nothing to list, its header
        // says so.
        if self.decided.is_empty() {
            return card_of("No site has settings of its own yet.").into_any_element();
        }
        let line = cx.theme().colors().line_soft;
        let sites: Vec<AnyElement> = self
            .decided
            .iter()
            .enumerate()
            .map(|(place, decided)| {
                let (site, on_intent) = (decided.site.to_string(), self.on_intent.clone());
                // Changes are made for the site, whatever its page.
                let url = format!("https://{site}/");
                let mut rows = site_panel::site_rows(
                    &format!("settings-site-{place}"),
                    &url,
                    decided.choices,
                    &self.permissions,
                    &self.on_intent,
                );
                rows.push(SettingRow::new(
                    "Reset",
                    "Back to the defaults. The site asks again.",
                    Button::new(("forget-permissions", place))
                        .label("Reset")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| {
                            on_intent(Intent::ForgetPermissions(site.clone()), window, cx)
                        }),
                ));
                let last = rows.len() - 1;
                div()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        Collapsible::new(("settings-site", place), decided.site.clone())
                            .meta(decided.decisions.clone())
                            .inset(tokens::SPACE_3)
                            .children(
                                rows.into_iter()
                                    .enumerate()
                                    .map(|(at, row)| row.dense().divided(at < last)),
                            ),
                    )
                    .into_any_element()
            })
            .collect();
        let on_intent = self.on_intent.clone();
        let reset_all = SettingRow::new(
            "Reset all",
            "Every site has the defaults and asks again.",
            Button::new("forget-all-permissions")
                .label("Reset all")
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(move |_, window, cx| {
                    on_intent(Intent::AskToForget(Forgetting::Decisions), window, cx)
                }),
        );
        card_of("Sites with their own settings.")
            .children(sites)
            .child(reset_all)
            .into_any_element()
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
    /// that has them forgotten, as the list of the downloads does.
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
        let run = |command: Command| {
            let on_intent = self.on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(command), window, cx)
            }
        };
        let quit = self.settings.clear_on_quit;
        let clear_cookies_on_quit =
            self.change(|settings, on| settings.clear_on_quit.cookies = on == 1);
        let clear_history_on_quit =
            self.change(|settings, on| settings.clear_on_quit.history = on == 1);
        let mut cards = self.blocking();
        cards.extend([
            self.cookies(),
            self.connections(window, cx),
            self.permissions(cx),
            self.app_links(),
            self.passwords_and_autofill(),
            // What the browser keeps of where you went, on this computer
            // only. Clearing is the one red-edged button: the filled red is
            // kept for the dialog, where it is decided.
            card(
                Group::new()
                    .title("Browsing data")
                    .description("Kept on this computer only."),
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
                            .on_click(run(Command::ShowHistory)),
                    ),
                    self.downloads(),
                    SettingRow::new(
                        "Clear browsing data",
                        "History, cookies, cache and more, for a time range you choose.",
                        Button::new("clear-browsing-data")
                            .label("Clear…")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .variant(ButtonVariant::DangerOutline)
                            .on_click(run(Command::ClearBrowsingData)),
                    ),
                    SettingRow::new(
                        "Clear cookies and site data on quit",
                        "Signs you out of every site each time you quit.",
                        Switch::new("clear-cookies-on-quit", quit.cookies).on_change(
                            move |on, window, cx| {
                                clear_cookies_on_quit(usize::from(on), window, cx)
                            },
                        ),
                    ),
                    SettingRow::new(
                        "Clear history on quit",
                        "Visited pages and archived tabs go each time you quit.",
                        Switch::new("clear-history-on-quit", quit.history).on_change(
                            move |on, window, cx| {
                                clear_history_on_quit(usize::from(on), window, cx)
                            },
                        ),
                    ),
                ],
            ),
        ]);
        cards
    }

    /// The way to the list of the installed apps.
    fn apps_card(&self) -> AnyElement {
        let on_intent = self.on_intent.clone();
        card(
            Group::new().title("Apps"),
            vec![SettingRow::new(
                "Installed apps",
                "Sites that open in their own window.",
                Button::new("open-apps")
                    .label("Open")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::Run(Command::ShowApps), window, cx)
                    }),
            )],
        )
    }
}

impl RenderOnce for SettingsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let section = self.section;
        let on_intent = self.on_intent.clone();
        self.scroll.aim(cx);
        let cards = match section {
            Section::General => {
                let mut cards = self.general();
                cards.push(self.apps_card());
                cards
            }
            Section::Search => self.searching(cx),
            Section::Appearance => self.appearance(cx),
            Section::Privacy => self.privacy(window, cx),
            Section::Agents => self.agents(window, cx),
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
        // The keys reach the list as one stop, on the section shown, and
        // the arrows go from section to section.
        let keys = fndn::focus::handle(&"settings-sections".into(), true, window, cx);
        let ringed = fndn::focus::shows(&keys, window);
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
                    .relative()
                    .when(chosen, |row| {
                        row.track_focus(&keys)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .when(ringed, |row| {
                                row.child(fndn::focus::inset_ring(
                                    sidebar::ROW_RADIUS,
                                    colors.accent,
                                ))
                            })
                    })
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .h_full()
                    .px(px(tokens::SPACE_2))
                    .rounded(px(sidebar::ROW_RADIUS))
                    .font_weight(FontWeight::MEDIUM)
                    .when(chosen, |row| row.bg(colors.hover_2))
                    .text_color(if chosen { colors.ink } else { colors.ink_2 })
                    .child(
                        Icon::new(section_icon(shown))
                            .size(px(16.))
                            .color(if chosen { colors.ink } else { colors.ink_3 }),
                    )
                    .child(shown.label())
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::ShowSettingsSection(shown), window, cx)
                    }),
            );
        }

        // The section list: the page's title over the sections, which the
        // arrows go through.
        let side = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            .child(
                div()
                    .h(px(TITLE_HEIGHT))
                    .text_size(px(tokens::TEXT_XL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(
                div()
                    .on_key_down(move |event, window, cx| {
                        if event.keystroke.modifiers.modified() {
                            return;
                        }
                        let at = Section::ALL
                            .iter()
                            .position(|listed| *listed == section)
                            .unwrap_or(0);
                        let Some(to) =
                            fndn::focus::arrowed(&event.keystroke.key, at, Section::ALL.len())
                        else {
                            return;
                        };
                        cx.stop_propagation();
                        on_intent(Intent::ShowSettingsSection(Section::ALL[to]), window, cx);
                    })
                    .child(sections),
            );

        // How wide the page is, as it was last drawn: a page too narrow for
        // the list beside the cards, a pane of a split above all, has the
        // list above them, scrolling with them.
        let measured = window.use_keyed_state("settings-page-width", cx, |_, _| 0f32);
        let page_width = *measured.read(cx);
        let narrow = page_width > 0.
            && page_width
                < SECTIONS_WIDTH + GUTTER + LEAST_CARDS + 2. * built_in_page::COLUMN_MARGIN;
        let measure = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                measured.update(cx, |measured, cx| {
                    if (*measured - width).abs() > 0.5 {
                        *measured = width;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        // The page scrolls under the pointer wherever it is, with the bar at
        // the window's edge; beside the cards, the section list stays where
        // it is, laid over the room the cards leave it.
        let width = SECTIONS_WIDTH + GUTTER + COLUMN_WIDTH + 2. * built_in_page::COLUMN_MARGIN;
        let row = || {
            div()
                .flex()
                .gap(px(GUTTER))
                // Its margins are those of the other pages' column.
                .w(px(width))
                .max_w_full()
                .px(px(built_in_page::COLUMN_MARGIN))
        };
        let column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(tokens::SPACE_4))
            .pb(px(48.))
            .children(cards);
        let (content, side) = if narrow {
            // Above the cards, the sections are fndn's tabs, in a row: a
            // list of them would push the cards down a screen.
            let at = Section::ALL
                .iter()
                .position(|listed| *listed == section)
                .unwrap_or(0);
            let tabs = Section::ALL.into_iter().fold(
                Tabs::new("settings-section-tabs", at).on_change({
                    let on_intent = self.on_intent.clone();
                    move |to, window, cx| {
                        if let Some(shown) = Section::ALL.get(to) {
                            on_intent(Intent::ShowSettingsSection(*shown), window, cx);
                        }
                    }
                }),
                |tabs, shown| tabs.tab(shown.label()),
            );
            let content = div()
                .flex()
                .flex_col()
                .w_full()
                .px(px(built_in_page::COLUMN_MARGIN))
                .pt(px(TOP))
                .gap(px(tokens::SPACE_4))
                .child(
                    div()
                        .h(px(TITLE_HEIGHT))
                        .text_size(px(tokens::TEXT_XL))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Settings"),
                )
                .child(tabs)
                .child(column);
            (content, None)
        } else {
            let content = div().flex().justify_center().child(
                row()
                    .child(div().flex_none().w(px(SECTIONS_WIDTH)))
                    // The first card stands level with the first section.
                    .child(column.pt(px(FIRST_CARD))),
            );
            (content, Some(side))
        };
        let cards = div()
            .id("settings-cards")
            .size_full()
            .overflow_y_scroll()
            .child(content)
            .child(fndn::focus::keep_in_view(self.scroll.handle()));
        div()
            .relative()
            .size_full()
            // In the page's shape: over a see-through frame a square corner
            // shows.
            .rounded(px(crate::page_area::RADIUS))
            .bg(colors.page)
            .text_size(px(tokens::TEXT_MD))
            .child(measure)
            .child(
                ScrollArea::element("settings-scroll", cards)
                    .tracking(self.scroll.handle())
                    .fill(),
            )
            .children(side.map(|side| {
                div().absolute().inset_0().flex().justify_center().child(
                    row()
                        .h_full()
                        .child(side.flex_none().w(px(SECTIONS_WIDTH)).pt(px(TOP))),
                )
            }))
    }
}

/// What turning the search suggestions on does, with `engine` the one
/// chosen: what is sent to it and when, said before anything is.
fn suggestions_hint(engine: &SearchEngine) -> String {
    let name = &engine.name;
    if engine.suggests() {
        format!(
            "Sends what you type to {name}, or to a bang's site. Never addresses or private tabs."
        )
    } else {
        format!("{name} doesn't offer suggestions.")
    }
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

/// The name of the setting of where Ctrl+Tab goes, by the key as the
/// keyboard has it.
fn ctrl_tab_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Control-Tab goes to"
    } else {
        "Ctrl+Tab goes to"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::permissions::{Decision, Permission};

    #[test]
    fn a_site_is_listed_once_with_all_that_is_its_own() {
        let mut permissions = Permissions::default();
        permissions.decide("https://b.example/", Permission::Camera, Decision::Allowed);
        permissions.decide(
            "https://a.example/",
            Permission::Location,
            Decision::Refused,
        );
        let mut sites = SiteSettings::default();
        sites.set(
            "https://b.example/",
            SiteChoices {
                javascript: false,
                ..SiteChoices::default()
            },
        );
        sites.set(
            "https://c.example/",
            SiteChoices {
                popups: true,
                ..SiteChoices::default()
            },
        );
        let listed: Vec<(String, String)> = decided(&permissions, &sites)
            .into_iter()
            .map(|decided| (decided.site.to_string(), decided.decisions.to_string()))
            .collect();
        assert_eq!(
            listed,
            [
                ("a.example".to_string(), "Location blocked".to_string()),
                (
                    "b.example".to_string(),
                    "Camera allowed · JavaScript off".to_string()
                ),
                ("c.example".to_string(), "Pop-ups allowed".to_string()),
            ]
        );
    }
}
