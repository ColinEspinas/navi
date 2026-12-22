//! The browser: what all of its windows share.
//!
//! The browser runs one engine, on one profile, and may have several
//! windows, each a [`Shell`] with its own session and pages. What belongs to
//! no window in particular is here: the engine, the profile and what is kept
//! in it (the settings, the history, the downloads, what the user decided
//! about permissions), the mods and what they make (the keymap, the search
//! engines), the icons of sites, the blocker, the updates, the sites trusted
//! anyway, and quitting. Each shell holds the browser and observes it: what
//! is changed from one window is drawn in all of them.
//!
//! The engine tells what happens in a page without saying in which window it
//! is. The tabs of every window are named from one source ([`TabIds`]), so a
//! page names one tab of one window, and what the page says goes to that
//! window: see [`page_event`]. What a page asks of the user (a permission, a
//! download, an app link) is asked in the window of the page.
//!
//! The browser quits when its last window closes, and closes all of them
//! when the user asks it to quit: see [`quit`].

use crate::{
    appearance,
    autofill::Autofill,
    blocking::{Blocking, Guard},
    keys,
    mod_sharing::ModSharing,
    mods_watch::{self, ModsWatch},
    passwords::{Passwords, PasswordsEvent},
    profile::Profile,
    profile_mods::{ModStores, ProfileMods},
    resuming::{self, Outcome, Resuming},
    safe_mode,
    search_suggestions::SearchSuggestions,
    shell::Shell,
    site_icons::SiteIcons,
    system,
    system_notifications::{self, Notifications},
    translation::Translations,
    updating::Updating,
    window_controls,
};
use browser_core::{
    Command, Downloads, History, Keymap, Permissions, Session, Settings, TabId, TabIds,
    address::{self, Search},
    archive::Archive,
    downloads::{DownloadId, DownloadState},
    layouts::Arranged,
    links_from_apps::LinksFromApps,
    mods::ViewPlace,
    permissions::{self, Decision, Permission},
    session::WindowPlacement,
    site_settings::{SiteChoices, SiteSettings},
    web_apps::{self, AppId, InstalledApp, InstalledApps},
};
use engine::{DialogAnswer, Engine, FetchError, FetchId, HostWindow, PageEvent, PermissionAnswer};
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, EntityId, EventEmitter, Global, Image,
    ImageFormat, Task, TaskExt as _, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowId, WindowOptions, px, size,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

mod clearing;
mod helping;
mod put_aside;
mod windows;

pub use clearing::cleared;
pub use windows::{
    Arrival, MoveTo, claim, move_tabs, open_new_window, open_saved_windows, publish, reveal_tab,
};

/// How long the browser waits, as it quits, for the icons of sites to be
/// written or deleted.
const ICONS_WRITTEN_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

/// What the browser read of the profile before it started its engine, and
/// goes on with.
pub struct Opened {
    pub profile: Profile,
    pub settings: Settings,
    pub mods: ProfileMods,
    /// What keeps ads and trackers out of pages.
    pub guard: Arc<Guard>,
    /// The versions of the browser fetched for this profile.
    pub updates: updater::Updates,
    /// The browser as it is installed, or why it cannot update itself.
    pub install: Result<updater::Install, updater::NotUpdatable>,
}

/// What the browser tells its windows, beyond that it changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserEvent {
    /// The mods changed which chords run which commands.
    KeymapChanged,
    /// The mods changed: a file edited, a mod added or taken away, one
    /// turned on or off.
    ModsChanged,
    /// The view of the mod with this id changed its store, in the window
    /// whose views are this entity: the views of that mod in the others
    /// are drawn again.
    ModStoreWritten { id: String, by: EntityId },
    /// The windows are laid out otherwise: another layout chosen, one of
    /// its options changed, or a mod it names come or gone.
    LayoutChanged,
    /// The engine is done with this clearing of browsing data.
    Cleared(engine::ClearingId),
}

/// What a window of the browser is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    /// A window of the spaces, the pinned tabs and the favorites, which
    /// every such window shares, with tabs of its own: its session is kept.
    /// See [`Browser::front_window`].
    Normal,
    /// Every tab of it is private, and nothing of it is kept.
    Private,
    /// A small window on one page, for a link another program handed
    /// over: nothing of it is kept, and its page goes to the window in
    /// front when the user asks.
    Mini,
    /// The window of an installed app: as a mini window, on the app's
    /// pages, and kept apart by the system's taskbar.
    App(AppId),
}

/// A window of the browser, while it is open.
#[derive(Clone, Copy)]
struct OpenWindow {
    handle: WindowHandle<Shell>,
    kind: WindowKind,
    /// When it last came to the front: see [`Browser::front_window`].
    front: u64,
}

/// A normal window as it was left, to open again so.
pub struct Restored {
    pub session: Session,
    pub placement: Option<WindowPlacement>,
    /// It is the one in front as the browser starts: it welcomes a new
    /// profile, and tells of an update.
    pub greets: bool,
}

/// Where the engine is to look up names, as the settings choose.
pub fn name_lookup(chosen: &browser_core::dns::SecureDns) -> engine::NameLookup {
    match chosen.server() {
        None => engine::NameLookup::Automatic,
        Some(server) => engine::NameLookup::Encrypted(server.template().to_string()),
    }
}

pub struct Browser {
    engine: Rc<Engine>,
    /// The extensions the user added, as the engine last told them: a
    /// window opened since starts with them, its pinned ones shown.
    extensions: Vec<engine::Extension>,
    profile: Profile,
    settings: Settings,
    history: History,
    history_unsaved: bool,
    /// The tabs that left the windows, to be found again.
    archive: Archive,
    archive_unsaved: bool,
    /// Counts the changes to the archive, which its page shows.
    archive_revision: u64,
    /// Counts the changes to what the history page shows: the history and
    /// the icons of its sites.
    visits_revision: u64,
    keymap: Keymap,
    /// The keymap before the user's own changes: see [`Browser::base_keymap`].
    base_keymap: Keymap,
    /// The mods of the profile, the browser's own among them.
    mods: ProfileMods,
    /// Follows the files of the user's mods as they are saved, while it
    /// can.
    _mods_watch: Option<ModsWatch>,
    /// The layout of the windows, as the settings choose it among those
    /// of the mods.
    layout: Arc<Arranged>,
    /// What the mods' views keep, which the views of every window share.
    mod_stores: Rc<RefCell<ModStores>>,
    /// The sites the mods have the command bar search, a plain search
    /// going to the one the settings choose.
    search: Search,
    /// The icons of sites, as their pages reported them, by site, and as
    /// the profile kept them. Kept by site and not by tab: a page brought
    /// back by Back does not report its icon again.
    icons: SiteIcons,
    blocking: Entity<Blocking>,
    /// Keeps the browser up to date.
    updating: Entity<Updating>,
    /// The coding agents being installed from the settings.
    installs: Entity<crate::chat::Installs>,
    /// The saved logins, and the password managers the user reads.
    passwords: Entity<Passwords>,
    /// The mods added from links, checked for updates, or found in the
    /// gallery.
    mod_sharing: Entity<ModSharing>,
    /// The saved addresses and cards.
    autofill: Entity<Autofill>,
    /// What translating pages needs: the engine and the models kept.
    translations: Entity<Translations>,
    /// The user asked to quit and start again on the version that is
    /// ready.
    restart_to_update: bool,
    /// The user asked to quit and start again, in safe mode or out of it.
    restart_in_safe_mode: Option<bool>,
    /// The sites the user went on to though their certificate is not
    /// trusted, as the engine has them, until the browser quits: the
    /// address field says so of their pages.
    trusted_anyway: HashSet<String>,
    /// Whether Navi is the system's browser, as last asked: when the
    /// browser started and each time one of its windows came back to the
    /// front, which it does after the system asked the user.
    is_default_browser: Option<bool>,
    /// The files kept from pages, in this run and in the ones before.
    downloads: Downloads,
    /// The downloads of an earlier run that go on from what arrived.
    resuming: Resuming,
    /// What the user decided sites may do.
    permissions: Permissions,
    /// What the user chose for sites beyond their permissions.
    site_settings: SiteSettings,
    /// The notifications of pages, shown as the system's.
    notifications: Notifications<NotifiedBy>,
    /// Where the tabs of every window are named from.
    tab_ids: TabIds,
    /// The windows open, the first opened first.
    windows: Vec<OpenWindow>,
    /// The normal windows together: what they share, and who holds what.
    together: windows::Together,
    /// The pages of private tabs, by the window they are in: the blocker
    /// is told all of them at once.
    private_pages: HashMap<WindowId, HashSet<engine::PageId>>,
    /// The keys a window takes from its pages for now, beyond those of the
    /// keymap: those of a list open over a page.
    held_keys: HashMap<WindowId, Vec<engine::KeyPress>>,
    /// The keys each window holds for the list of addresses or cards it
    /// has open over a page: apart from those of the login list, which may
    /// be asked for at the same moment.
    held_form_keys: HashMap<WindowId, Vec<engine::KeyPress>>,
    /// The engine keeps what private pages store, there being private tabs:
    /// those asleep find it again as they wake.
    private_storage_kept: bool,
    /// The user asked the browser to quit: every window is closing.
    quitting: bool,
    /// The user agreed to quit though downloads have not ended: no window
    /// asks again while the browser quits.
    downloads_agreed: bool,
    /// The last window closed: the browser has ended, and the engine is
    /// to shut down.
    ended: bool,
    /// The sites installed as apps.
    apps: InstalledApps,
    /// The icons of the installed apps, as they were drawn when installed.
    app_icons: HashMap<AppId, Arc<Image>>,
    /// The AI tools that reach the browser through `navi mcp`.
    agent: crate::agent::Agent,
    /// The saved sessions, and the main window closed last.
    put_aside: put_aside::PutAside,
    /// The user's notes, which every window shows.
    notes: Entity<crate::notes::NotesStore>,
}

impl EventEmitter<BrowserEvent> for Browser {}

/// The browser that runs, for what the application asks of it from outside
/// any window: the menu bar of a Mac.
struct Running(Entity<Browser>);

impl Global for Running {}

impl Browser {
    pub fn new(engine: Rc<Engine>, opened: Opened, cx: &mut Context<Self>) -> Self {
        let Opened {
            profile,
            settings,
            mods,
            guard,
            updates,
            install,
        } = opened;
        let base_keymap = mods.mods().keymap(browser_core::Keyboard::here());
        let keymap = keys_in_force(&settings, &mods, base_keymap.clone());
        engine.reserve_keys(
            keymap
                .reserved()
                .map(keys::press_of_chord)
                .chain(menu_keys()),
        );
        engine.take_unused_keys(keymap.page_first().map(keys::press_of_chord));
        let search = mods.mods().search_of(&settings);
        let layout = Arc::new(settings.arranged(mods.mods()));
        let blocking = cx.new(|cx| {
            Blocking::new(
                guard,
                &settings,
                profile.blocker_directory(),
                engine.clone(),
                cx,
            )
        });
        // What the settings say of blocking changes as lists arrive.
        cx.observe(&blocking, |_, _, cx| cx.notify()).detach();
        let updating = cx.new(|cx| {
            Updating::new(
                engine.clone(),
                updates,
                install,
                settings.update_by_itself,
                cx,
            )
        });
        // What the settings say of updates changes as a version comes.
        cx.observe(&updating, |_, _, cx| cx.notify()).detach();
        let installs = cx.new(|_| crate::chat::Installs::new(engine.clone(), &profile));
        // What the settings say of an agent changes as it installs.
        cx.observe(&installs, |_, _, cx| cx.notify()).detach();
        // A sign-in's page opens in a tab, as a link from another program.
        cx.subscribe(&installs, |_, _, event, cx| {
            if let crate::chat::InstallsEvent::OpenPage(page) = event {
                let (browser, pages) = (cx.entity(), vec![page.clone()]);
                cx.defer(move |cx| launched(&browser, pages, cx));
            }
        })
        .detach();
        let passwords = cx.new(|_| {
            Passwords::open(
                profile.directory(),
                profile.is_for_trying(),
                settings.password_managers.clone(),
            )
        });
        // What the settings and the pages offer changes with the logins.
        cx.observe(&passwords, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&passwords, |browser, _, event, cx| match event {
            PasswordsEvent::NeverSave(origins) => {
                let mut settings = browser.settings.clone();
                for origin in origins {
                    settings.set_never_saves_on(origin, true);
                }
                browser.change_settings(settings, cx);
            }
        })
        .detach();
        // In safe mode the folder is not read, nor watched.
        let mods_watch = (!mods.is_safe_mode())
            .then(|| watch_mods(&mods, cx))
            .flatten();
        let mod_sharing = cx.new(|_| ModSharing::new(engine.clone(), profile.mods_directory()));
        let autofill = cx.new(|_| Autofill::open(profile.directory(), profile.is_for_trying()));
        // What the pages offer changes with the addresses and cards.
        cx.observe(&autofill, |_, _, cx| cx.notify()).detach();
        let translations =
            cx.new(|_| Translations::new(engine.clone(), profile.directory().join("translations")));
        let (icons, icons_found) = SiteIcons::open(profile.icons_directory());
        let notes = cx.new(|_| crate::notes::NotesStore::open(&profile));
        crate::installed::note_version();
        let mut browser = Self {
            _mods_watch: mods_watch,
            history: profile.load_history(),
            apps: profile.load_apps(),
            history_unsaved: false,
            archive: profile.load_archive(),
            put_aside: put_aside::PutAside::open(&profile),
            archive_unsaved: false,
            archive_revision: 0,
            visits_revision: 0,
            permissions: profile.load_permissions(),
            site_settings: profile.load_site_settings(),
            notifications: Notifications::new(profile.is_for_trying()),
            downloads: profile.load_downloads(),
            resuming: Resuming::default(),
            keymap,
            base_keymap,
            mod_stores: Rc::new(RefCell::new(ModStores::new(profile.mod_data_directory()))),
            mods,
            layout,
            search,
            settings,
            engine,
            profile,
            icons,
            blocking,
            updating,
            installs,
            passwords,
            mod_sharing,
            autofill,
            translations,
            restart_to_update: false,
            restart_in_safe_mode: None,
            trusted_anyway: HashSet::new(),
            is_default_browser: crate::default_browser::is_default(),
            tab_ids: TabIds::new(),
            windows: Vec::new(),
            together: windows::Together::default(),
            private_pages: HashMap::new(),
            held_keys: HashMap::new(),
            held_form_keys: HashMap::new(),
            private_storage_kept: false,
            quitting: false,
            downloads_agreed: false,
            ended: false,
            app_icons: HashMap::new(),
            agent: crate::agent::Agent::default(),
            notes,
            extensions: Vec::new(),
        };
        browser.give_engine_site_settings();
        browser.hear_notification_clicks(cx);
        browser.take_in_icons(icons_found, cx);
        // The icons of the apps are small, and shown in each of their
        // windows and in their list.
        let apps = browser.profile.apps_directory();
        browser.app_icons = browser
            .apps
            .iter()
            .filter_map(|app| {
                let png = crate::os_apps::icon_png(&apps, app.id)?;
                Some((app.id, Arc::new(Image::from_bytes(ImageFormat::Png, png))))
            })
            .collect();
        browser.look_for_downloads(cx);
        browser.follow_ai_control(cx);
        browser.clear_what_the_last_quit_left(cx);
        browser
    }

    pub fn engine(&self) -> &Rc<Engine> {
        &self.engine
    }

    /// The extensions the user added, as the engine last told them.
    pub fn extensions(&self) -> &[engine::Extension] {
        &self.extensions
    }

    /// The AI tools that reach the browser.
    pub fn agent(&self) -> &crate::agent::Agent {
        &self.agent
    }

    pub fn agent_mut(&mut self) -> &mut crate::agent::Agent {
        &mut self.agent
    }

    /// The user's notes.
    pub fn notes(&self) -> &Entity<crate::notes::NotesStore> {
        &self.notes
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// The keys before the user's own changes to them: the ones the
    /// browser comes with, as the mods changed them.
    pub fn base_keymap(&self) -> &Keymap {
        &self.base_keymap
    }

    /// Takes up the keymap again, from the mods and the user's changes,
    /// and has the pages and the windows follow it.
    fn follow_keys(&mut self, cx: &mut Context<Self>) {
        self.base_keymap = self.mods.mods().keymap(browser_core::Keyboard::here());
        self.keymap = keys_in_force(&self.settings, &self.mods, self.base_keymap.clone());
        self.reserve_keys();
        self.engine
            .take_unused_keys(self.keymap.page_first().map(keys::press_of_chord));
        crate::app_menu::show_keys(&self.keymap, cx);
        cx.emit(BrowserEvent::KeymapChanged);
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// Changes each time what the history page shows does.
    pub fn visits_revision(&self) -> u64 {
        self.visits_revision
    }

    pub fn mods(&self) -> &ProfileMods {
        &self.mods
    }

    /// The layout of the windows: see [`browser_core::layouts`].
    pub fn layout(&self) -> &Arc<Arranged> {
        &self.layout
    }

    /// Lays the windows out again, as the settings and the mods say now.
    fn follow_layout(&mut self, cx: &mut Context<Self>) {
        let layout = self.settings.arranged(self.mods.mods());
        if *self.layout != layout {
            self.layout = Arc::new(layout);
            cx.emit(BrowserEvent::LayoutChanged);
        }
    }

    /// What the mods' views keep, for a window's views to read and write.
    pub fn mod_stores(&self) -> Rc<RefCell<ModStores>> {
        self.mod_stores.clone()
    }

    /// The view of the mod `id` stopped, for `problem`, or runs again with
    /// none: the settings say so, and so does the mod's folder.
    pub fn mod_view_stopped(
        &mut self,
        id: &str,
        place: ViewPlace,
        problem: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.mods.view_stopped(id, place, problem) {
            cx.notify();
        }
    }

    /// The view of the mod `id` changed its store, in the window whose
    /// views are `by`: the others draw theirs again.
    pub fn mod_store_written(&mut self, id: &str, by: EntityId, cx: &mut Context<Self>) {
        cx.emit(BrowserEvent::ModStoreWritten {
            id: id.to_string(),
            by,
        });
    }

    pub fn search(&self) -> &Search {
        &self.search
    }

    /// The icons of sites, by site ([`address::site_of`]). One the browser
    /// has not seen in this run is read from the profile as it is asked
    /// for, and the windows are drawn again once it is there.
    pub fn icons(&self) -> &SiteIcons {
        &self.icons
    }

    /// Shows the icons read from the profile as they arrive.
    fn take_in_icons(
        &mut self,
        mut found: futures::channel::mpsc::UnboundedReceiver<crate::site_icons::Found>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |browser, cx| {
            use futures::StreamExt as _;
            while let Some(first) = found.next().await {
                // Those that came together are shown together.
                let mut arrived = vec![first];
                while let Ok(more) = found.try_recv() {
                    arrived.push(more);
                }
                let shown = browser.update(cx, |browser, cx| {
                    if browser.icons.found(arrived) {
                        browser.visits_revision += 1;
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn blocking(&self) -> &Entity<Blocking> {
        &self.blocking
    }

    pub fn installs(&self) -> &Entity<crate::chat::Installs> {
        &self.installs
    }

    pub fn updating(&self) -> &Entity<Updating> {
        &self.updating
    }

    pub fn translations(&self) -> &Entity<Translations> {
        &self.translations
    }

    pub fn passwords(&self) -> &Entity<Passwords> {
        &self.passwords
    }

    pub fn autofill(&self) -> &Entity<Autofill> {
        &self.autofill
    }

    pub fn mod_sharing(&self) -> &Entity<ModSharing> {
        &self.mod_sharing
    }

    pub fn downloads(&self) -> &Downloads {
        &self.downloads
    }

    pub fn permissions(&self) -> &Permissions {
        &self.permissions
    }

    pub fn site_settings(&self) -> &SiteSettings {
        &self.site_settings
    }

    pub fn is_default_browser(&self) -> Option<bool> {
        self.is_default_browser
    }

    /// Where a new window names its tabs from.
    pub fn tab_ids(&self) -> TabIds {
        self.tab_ids.clone()
    }

    /// Whether the user went on to the site of `url` though its certificate
    /// is not trusted.
    pub fn is_trusted_anyway(&self, url: &str) -> bool {
        url.starts_with("https://") && self.trusted_anyway.contains(&engine::trusted_site(url))
    }

    /// The user goes on to the site of `url` though its certificate is not
    /// trusted, until the browser quits.
    pub fn trust_anyway(&mut self, url: &str) {
        self.trusted_anyway.insert(engine::trusted_site(url));
    }

    /// Makes `settings` the settings: kept, saved and followed at once, in
    /// every window.
    pub fn change_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        if self.settings == settings {
            return;
        }
        if self.settings.block_third_party_cookies != settings.block_third_party_cookies {
            self.engine
                .block_third_party_cookies(settings.block_third_party_cookies);
        }
        if self.settings.keep_to_https != settings.keep_to_https {
            self.engine.keep_to_https(settings.keep_to_https);
        }
        if self.settings.secure_dns != settings.secure_dns {
            self.engine.look_up_names(name_lookup(&settings.secure_dns));
        }
        if self.settings.password_managers != settings.password_managers {
            let managers = settings.password_managers.clone();
            self.passwords
                .update(cx, |passwords, cx| passwords.follow(managers, cx));
        }
        if self.settings.languages != settings.languages {
            // What sites are told holds until the next start: the engine
            // takes it once.
            self.engine
                .check_spelling_in(crate::system::languages(settings.languages).spelled);
        }
        if self.settings.update_by_itself != settings.update_by_itself {
            let on = settings.update_by_itself;
            self.updating
                .update(cx, |updating, cx| updating.set_on(on, cx));
        }
        let clear_on_quit_changed = self.settings.clear_on_quit != settings.clear_on_quit;
        let ai_control_changed = self.settings.ai_control != settings.ai_control;
        let mods_changed = self.settings.mods_switched() != settings.mods_switched();
        let keys_changed = self.settings.keys != settings.keys;
        self.settings = settings;
        self.profile.save_settings(&self.settings);
        self.search = self.mods.mods().search_of(&self.settings);
        if mods_changed {
            self.reload_mods(cx);
        } else if keys_changed {
            self.follow_keys(cx);
        }
        if ai_control_changed {
            self.follow_ai_control(cx);
        }
        if clear_on_quit_changed {
            self.follow_clear_on_quit();
        }
        self.follow_layout(cx);
        self.apply_appearance(cx);
        let settings = &self.settings;
        self.blocking
            .update(cx, |blocking, cx| blocking.follow(settings, cx));
        cx.notify();
    }

    /// Makes the shell and the pages look as the settings ask, under the
    /// system's light or dark.
    pub fn apply_appearance(&self, cx: &mut App) {
        appearance::apply(
            &self.settings,
            &self.mods.mods().themes(),
            &self.layout.look,
            cx.window_appearance(),
            cx,
        );
        self.engine
            .set_page_look(appearance::page_look(&self.settings, cx));
    }

    /// Reads the mods again, and follows them if anything changed: a file
    /// edited, a mod added or taken away, one turned on or off.
    pub fn reload_mods(&mut self, cx: &mut Context<Self>) {
        let Some(reloaded) = self.mods.reload(&self.settings.mods_switched()) else {
            return;
        };
        log::info!("the mods changed: following them");
        if reloaded.restyle {
            // Site scripts run as a page loads, and wait for the next one;
            // styles are taken by the pages already shown.
            self.engine.restyle_pages();
        }
        self.search = self.mods.mods().search_of(&self.settings);
        self.follow_keys(cx);
        cx.emit(BrowserEvent::ModsChanged);
        self.follow_layout(cx);
        // A theme in force may have changed, or come, or gone.
        self.apply_appearance(cx);
        cx.notify();
    }

    /// The user is back in a window of the browser: a mod edited in another
    /// program is followed, and so is the browser they chose in the
    /// system's settings.
    pub fn user_is_back(&mut self, cx: &mut Context<Self>) {
        self.reload_mods(cx);
        let is_default = crate::default_browser::is_default();
        if self.is_default_browser != is_default {
            self.is_default_browser = is_default;
            cx.notify();
        }
    }

    /// Offers Navi to the system as its browser.
    pub fn make_default_browser(&self) {
        if let Err(error) = crate::default_browser::make_default() {
            log::error!("{error}");
        }
    }

    /// Shows the folder the user's mods are in, in the system's file manager.
    pub fn open_mods_folder(&self, cx: &App) {
        match self.mods.folder() {
            Ok(folder) => cx.open_with_system(folder),
            Err(error) => log::error!("the folder of the mods could not be made: {error}"),
        }
    }

    /// Puts a copy of the shipped mod with this id among the user's, to be
    /// changed, and shows it.
    pub fn copy_shipped_mod(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.mods.copy_shipped(id) {
            Ok(copy) => {
                self.reload_mods(cx);
                cx.open_with_system(&copy);
            }
            Err(error) => log::error!("the mod {id} could not be copied: {error}"),
        }
    }

    /// Looks for a new version of the browser now.
    pub fn check_for_updates(&self, cx: &mut App) {
        self.updating.update(cx, |updating, cx| updating.check(cx));
    }

    /// Starts counting what the blocker refuses over.
    pub fn forget_blocking_counts(&self, cx: &mut App) {
        self.blocking
            .update(cx, |blocking, cx| blocking.forget_counts(cx));
    }

    /// Has the pages leave `keys` to `window`, beyond the keymap's, until it
    /// holds others: none gives them back. A press of one comes as a page's
    /// key press, to the window whose page had the keyboard.
    pub fn hold_keys(&mut self, window: WindowId, keys: Vec<engine::KeyPress>) {
        let before = if keys.is_empty() {
            self.held_keys.remove(&window)
        } else {
            self.held_keys.insert(window, keys.clone())
        };
        if before.unwrap_or_default() != keys {
            self.reserve_keys();
        }
    }

    /// Has the pages leave `keys` to `window` for its list of addresses or
    /// cards, as [`Browser::hold_keys`] for its login list.
    pub fn hold_form_keys(&mut self, window: WindowId, keys: Vec<engine::KeyPress>) {
        let before = if keys.is_empty() {
            self.held_form_keys.remove(&window)
        } else {
            self.held_form_keys.insert(window, keys.clone())
        };
        if before.unwrap_or_default() != keys {
            self.reserve_keys();
        }
    }

    /// Tells the engine the keys it takes from pages: the keymap's, the menu
    /// bar's, and those the windows hold.
    fn reserve_keys(&self) {
        let held = self
            .held_keys
            .values()
            .chain(self.held_form_keys.values())
            .flatten()
            .cloned();
        self.engine.reserve_keys(
            self.keymap
                .reserved()
                .map(keys::press_of_chord)
                .chain(menu_keys())
                .chain(held),
        );
    }

    /// Says which pages of a window are those of private tabs: what the
    /// blocker refuses them is not written down. All of them, each time,
    /// the asleep ones too: what sites store for private tabs is kept
    /// while there is one.
    pub fn keep_private(&mut self, window: WindowId, pages: HashSet<engine::PageId>, cx: &App) {
        if pages.is_empty() {
            self.private_pages.remove(&window);
        } else {
            self.private_pages.insert(window, pages);
        }
        self.blocking.read(cx).keep_private(
            self.private_pages
                .values()
                .flat_map(|pages| pages.iter().copied())
                .collect(),
        );
        self.follow_private_tabs();
    }

    /// Has the engine keep what sites store for private tabs while there
    /// is one, awake or asleep, and let it go with the last of them.
    fn follow_private_tabs(&mut self) {
        let kept = !self.private_pages.is_empty();
        if self.private_storage_kept != kept {
            self.private_storage_kept = kept;
            self.engine.keep_private_storage(kept);
        }
    }

    /// A page closed: the blocker forgets what it refused it.
    pub fn forget_page(&self, page: engine::PageId, cx: &App) {
        self.blocking.read(cx).forget_page(page);
    }

    /// A page was shown `url`, now.
    pub fn record_visit(&mut self, url: &str, now: u64, cx: &mut Context<Self>) {
        self.history.record_visit(url, now);
        self.history_changed();
        cx.notify();
    }

    /// The page on `url` is called `title`.
    pub fn record_title(&mut self, url: &str, title: &str, cx: &mut Context<Self>) {
        self.history.record_title(url, title);
        self.history_changed();
        cx.notify();
    }

    /// Forgets this visited page.
    pub fn forget_visited(&mut self, url: &str, cx: &mut Context<Self>) {
        self.history.forget(url);
        self.history_changed();
        cx.notify();
    }

    /// Changes the history as `change` does, and gives back what it says.
    pub fn change_history<R>(
        &mut self,
        change: impl FnOnce(&mut History) -> R,
        cx: &mut Context<Self>,
    ) -> R {
        let said = change(&mut self.history);
        self.history_changed();
        cx.notify();
        said
    }

    /// The tabs that left the windows.
    pub fn archive(&self) -> &Archive {
        &self.archive
    }

    /// Changes each time the archive does.
    pub fn archive_revision(&self) -> u64 {
        self.archive_revision
    }

    /// Changes the archive as  does, and gives back what it says.
    pub fn change_archive<R>(
        &mut self,
        change: impl FnOnce(&mut Archive) -> R,
        cx: &mut Context<Self>,
    ) -> R {
        let said = change(&mut self.archive);
        self.archive_changed();
        cx.notify();
        said
    }

    fn archive_changed(&mut self) {
        self.archive_unsaved = true;
        self.archive_revision += 1;
    }

    /// The history is not what was saved, nor what its page shows.
    fn history_changed(&mut self) {
        self.history_unsaved = true;
        self.visits_revision += 1;
    }

    /// Keeps the icon the page at `url` reported, for its site, and in the
    /// profile, unless the page is `private`. When there are too many,
    /// those of the sites not in `open` are let go.
    pub fn remember_icon(
        &mut self,
        url: &str,
        png: Vec<u8>,
        private: bool,
        open: HashSet<&str>,
        cx: &mut App,
    ) {
        let Some(dropped) = self.icons.remember(url, png, private, &open) else {
            return;
        };
        self.visits_revision += 1;
        for icon in dropped {
            // The toolkit keeps the decoded image until told to let go of it.
            icon.remove_asset(cx);
        }
    }

    /// What the user decided about all of `asked` for the site of `origin`,
    /// when they decided the same for each.
    pub fn decision_for(
        &self,
        origin: &str,
        asked: impl IntoIterator<Item = Permission>,
    ) -> Option<Decision> {
        self.permissions.decision_for(origin, asked)
    }

    /// Keeps what the user decided about `asked` for the site of `origin`.
    pub fn decide(
        &mut self,
        origin: &str,
        asked: impl IntoIterator<Item = Permission>,
        decision: Decision,
        cx: &mut Context<Self>,
    ) {
        let now = system::now();
        for permission in asked {
            self.permissions
                .decide_at(origin, permission, decision, now);
        }
        self.profile.save_permissions(&self.permissions);
        cx.notify();
    }

    /// Gives `permission` for the site of `url` the decision `decision`,
    /// or, with none, has the site ask again the next time it needs it.
    pub fn set_permission(
        &mut self,
        url: &str,
        permission: Permission,
        decision: Option<Decision>,
        cx: &mut Context<Self>,
    ) {
        match decision {
            Some(decision) => self.permissions.decide(url, permission, decision),
            None => self.permissions.forget(url, permission),
        }
        // The engine keeps the answers it was given and would go on giving
        // them without asking: it forgets them, and asks again, to be
        // answered as the user now decided.
        self.engine
            .forget_permissions(permissions::origins_of(address::site_of(url)));
        self.profile.save_permissions(&self.permissions);
        cx.notify();
    }

    /// Makes `choices` what holds for the site of `url`: the engine
    /// follows them in the pages it loads from now on.
    pub fn set_site_choices(&mut self, url: &str, choices: SiteChoices, cx: &mut Context<Self>) {
        let site = address::site_of(url).to_string();
        let autoplay_was = self.site_settings.choices(url).autoplay;
        self.site_settings.set(url, choices);
        self.profile.save_site_settings(&self.site_settings);
        self.give_engine_choices(&site, choices);
        if choices.autoplay != autoplay_was {
            self.give_engine_autoplay();
        }
        cx.notify();
    }

    /// Gives the site of `url` the defaults back, of its permissions and
    /// of what else was chosen for it, or every site with `None`.
    pub fn reset_sites(&mut self, site: Option<&str>, cx: &mut Context<Self>) {
        let sites: Vec<String> = match site {
            Some(site) => vec![site.to_string()],
            None => self
                .permissions
                .sites()
                .chain(self.site_settings.sites())
                .map(str::to_string)
                .collect(),
        };
        for site in &sites {
            self.permissions.forget_site(site);
            if self.site_settings.choices(site) != SiteChoices::default() {
                self.site_settings.forget_site(site);
                self.give_engine_choices(site, SiteChoices::default());
            }
        }
        // The profile is written, and the engine forgets too. It keeps some
        // answers by itself, origin by origin, and would go on giving them
        // without asking.
        self.profile.save_permissions(&self.permissions);
        self.profile.save_site_settings(&self.site_settings);
        self.give_engine_autoplay();
        self.engine
            .forget_permissions(sites.iter().flat_map(|site| permissions::origins_of(site)));
        cx.notify();
    }

    /// The page `page`, of the tab `tab`, shows a notification: it is
    /// shown as the system's, unless the user blocked notifications for its
    /// site.
    pub fn notify(&mut self, tab: TabId, page: engine::PageId, notification: engine::Notification) {
        if self
            .permissions
            .decision(&notification.url, Permission::Notifications)
            == Some(Decision::Refused)
        {
            log::info!("a notification of a site where they are blocked is not shown");
            return;
        }
        self.notifications.show(system_notifications::Shown {
            title: notification.title,
            body: notification.body,
            site: address::site_shown(&notification.url).to_string(),
            tag: notification.tag,
            from: NotifiedBy {
                tab,
                page,
                id: notification.id,
            },
        });
    }

    /// The page closed a notification it showed: it goes from the screen.
    pub fn notification_closed(
        &mut self,
        tab: TabId,
        page: engine::PageId,
        id: engine::NotificationId,
    ) {
        self.notifications.close(&NotifiedBy { tab, page, id });
    }

    /// Waits on the clicks on the notifications shown, for as long as the
    /// browser runs.
    fn hear_notification_clicks(&mut self, cx: &mut Context<Self>) {
        let Some(mut clicks) = self.notifications.clicks() else {
            return;
        };
        cx.spawn(async move |browser, cx| {
            use futures::StreamExt as _;
            while let Some(key) = clicks.next().await {
                if browser
                    .update(cx, |browser, cx| browser.notification_clicked(key, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// The user clicked a notification: the window and the tab of the page
    /// that showed it come forward, and the page hears the click.
    fn notification_clicked(&mut self, key: system_notifications::Key, cx: &mut Context<Self>) {
        let Some(by) = self.notifications.clicked(key) else {
            return;
        };
        // The window that holds the page first: a pinned tab is in each.
        let holder = self
            .windows()
            .into_iter()
            .find(|handle| handle.read(cx).is_ok_and(|shell| shell.has_page_of(by.tab)));
        for handle in holder.into_iter().chain(self.windows()) {
            let shown = handle
                .update(cx, |shell, window, cx| shell.reveal_tab(by.tab, window, cx))
                .unwrap_or(false);
            if shown {
                break;
            }
        }
        self.engine.click_notification(by.page, by.id);
    }

    /// Tells the engine every choice kept for a site: Chromium keeps them
    /// too, but not for the private pages, and the profile is what counts.
    fn give_engine_site_settings(&self) {
        for site in self.site_settings.sites() {
            self.give_engine_choices(site, self.site_settings.choices(site));
        }
        self.give_engine_autoplay();
    }

    fn give_engine_choices(&self, site: &str, choices: SiteChoices) {
        self.engine.set_site_rules(
            permissions::origins_of(site),
            engine::SiteRules {
                javascript: choices.javascript,
                popups: choices.popups,
            },
        );
    }

    fn give_engine_autoplay(&self) {
        self.engine.block_autoplay_on(
            self.site_settings
                .autoplay_blocked()
                .map(str::to_string)
                .collect(),
        );
    }

    /// A page gives a file to keep, named `name`. Says where it goes, and
    /// whether it is a download of its own: the engine asks again for one
    /// it takes up after a break, which goes on where it was going.
    pub fn download_asked(
        &mut self,
        download: engine::DownloadId,
        name: &str,
        from: Option<String>,
        cx: &mut Context<Self>,
    ) -> Begun {
        let going = self
            .downloads
            .receiving()
            .find(|one| one.id() == download.0)
            .map(|one| one.path().to_path_buf());
        if let Some(path) = going {
            self.engine.save_download(download, path);
            return Begun::TakenUp;
        }
        let directory = self.profile.downloads_directory();
        let path = self.downloads.place(&directory, name, |path| path.exists());
        self.engine.save_download(download, &path);
        self.downloads.begin(download.0, path);
        self.downloads.began_at(download.0, system::now());
        if let Some(url) = from {
            self.downloads.fetched_from(download.0, url);
        }
        self.profile.save_downloads(&self.downloads);
        cx.notify();
        let begun = self.downloads.iter().next().map(|begun| begun.name());
        Begun::New(begun)
    }

    /// So much of a file has arrived.
    pub fn download_received(
        &mut self,
        download: DownloadId,
        bytes: u64,
        of: Option<u64>,
        per_second: u64,
        cx: &mut Context<Self>,
    ) {
        self.downloads.receive(download, bytes, of, per_second);
        cx.notify();
    }

    /// A download is over. Tells what to say of it: nothing for one the
    /// user stopped, who knows.
    pub fn download_ended(
        &mut self,
        download: DownloadId,
        state: DownloadState,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let said = self
            .downloads
            .end(download, state)
            .and_then(|ended| match state {
                DownloadState::Saved => Some(format!("{} downloaded", ended.name())),
                DownloadState::Failed => Some(format!("Couldn't download {}", ended.name())),
                _ => None,
            });
        self.profile.save_downloads(&self.downloads);
        cx.notify();
        said
    }

    /// A download was paused, or broke: it waits to go on.
    pub fn download_halted(&mut self, download: DownloadId, paused: bool, cx: &mut Context<Self>) {
        if paused {
            self.downloads.pause(download);
        } else {
            self.downloads.interrupt(download);
        }
        self.profile.save_downloads(&self.downloads);
        cx.notify();
    }

    /// Lists a file the browser saved itself in the downloads folder, as a
    /// capture of a page, with the downloads.
    pub fn add_saved_file(&mut self, path: PathBuf, size: u64, cx: &mut Context<Self>) {
        self.downloads.add_saved(path, size);
        self.profile.save_downloads(&self.downloads);
        cx.notify();
    }

    /// Where a file the browser saves itself, named `name`, goes: in the
    /// downloads folder, under a name no other file there has.
    pub fn place_saved_file(&self, name: &str) -> PathBuf {
        let directory = self.profile.downloads_directory();
        self.downloads.place(&directory, name, |path| path.exists())
    }

    /// Stops receiving this file. The list says it stopped when the engine
    /// does.
    pub fn cancel_download(&mut self, download: DownloadId, cx: &mut Context<Self>) {
        if self.resuming.cancel(&self.engine, download) {
            return;
        }
        // One that goes on from what arrived, and waits: nothing receives
        // it, and what arrived goes.
        let waiting = self
            .downloads
            .iter()
            .find(|one| one.id() == download && one.state().is_under_way())
            .and_then(|one| one.partial().map(PathBuf::from));
        if let Some(partial) = waiting {
            let _ = std::fs::remove_file(partial);
            self.downloads.end(download, DownloadState::Cancelled);
            self.profile.save_downloads(&self.downloads);
            cx.notify();
            return;
        }
        self.engine.cancel_download(engine::DownloadId(download));
    }

    /// Pauses this download. The list says it waits when it does.
    pub fn pause_download(&mut self, download: DownloadId) {
        if !self.resuming.pause(&self.engine, download) {
            self.engine.pause_download(engine::DownloadId(download));
        }
    }

    /// Has this download go on from what arrived: in the engine that runs
    /// it, or, for one the browser had closed on, from its file of what
    /// arrived.
    pub fn resume_download(&mut self, download: DownloadId, cx: &mut Context<Self>) {
        let Some(one) = self
            .downloads
            .iter()
            .find(|one| one.id() == download && one.can_resume())
            .cloned()
        else {
            return;
        };
        if one.partial().is_none() {
            self.engine.resume_download(engine::DownloadId(download));
            return;
        }
        if self.resuming.start(&self.engine, &one, one.size()) {
            self.downloads.go_on(download);
        } else {
            // Its file of what arrived is gone: it can only start again.
            self.downloads.lose_partial(download);
        }
        self.profile.save_downloads(&self.downloads);
        cx.notify();
    }

    /// The file of a download that goes on holds `bytes`.
    fn download_going(&mut self, fetch: FetchId, bytes: u64, cx: &mut Context<Self>) {
        if let Some((download, bytes, of, per_second)) = self.resuming.saving(fetch, bytes) {
            self.downloads.receive(download, bytes, of, per_second);
            cx.notify();
        }
    }

    /// The fetch of a download that goes on is over.
    fn download_went_on(
        &mut self,
        fetch: FetchId,
        result: Result<u64, FetchError>,
        cx: &mut Context<Self>,
    ) {
        let Some((download, outcome)) = self.resuming.saved(fetch, &result) else {
            return;
        };
        let files = self
            .downloads
            .iter()
            .find(|one| one.id() == download)
            .and_then(|one| Some((one.partial()?.to_path_buf(), one.path().to_path_buf())));
        match (outcome, files) {
            (Outcome::Whole, Some((partial, path))) => {
                match resuming::put_in_place(&self.downloads, &partial, &path) {
                    Ok(place) => {
                        self.downloads.saved_at(download, place);
                    }
                    Err(error) => {
                        log::warn!("{} could not be put in place: {error}", path.display());
                        self.downloads.interrupt(download);
                    }
                }
            }
            (Outcome::Cancelled, files) => {
                if let Some((partial, _)) = files {
                    let _ = std::fs::remove_file(partial);
                }
                self.downloads.end(download, DownloadState::Cancelled);
            }
            (Outcome::Paused, _) => self.downloads.pause(download),
            (Outcome::Whole | Outcome::Broke, _) => self.downloads.interrupt(download),
        }
        self.profile.save_downloads(&self.downloads);
        cx.notify();
    }

    /// The browser ends while downloads are under way: what arrived of
    /// each, but a private tab's, is kept beside it, to go on from at the
    /// next start. The engine removes the files it was writing as it quits.
    fn keep_partial_downloads(&mut self) {
        let under_way: Vec<(DownloadId, PathBuf)> = self
            .downloads
            .receiving()
            .filter(|one| one.partial().is_none() && one.url().is_some())
            .map(|one| (one.id(), one.path().to_path_buf()))
            .collect();
        if under_way.is_empty() {
            return;
        }
        for (download, path) in under_way {
            if let Some(partial) = resuming::keep_partial(&path) {
                self.downloads.keep_partial(download, partial);
            }
        }
        self.profile.save_downloads(&self.downloads);
    }

    /// Shows this file where it is, in the system's file manager. `false`
    /// when there is nothing to show: a file gone since it was last looked
    /// for is looked for again, so that its row says so, in place of a file
    /// manager that opens on nothing.
    pub fn reveal_download(&mut self, download: DownloadId, cx: &mut Context<Self>) -> bool {
        let file: Option<PathBuf> = self
            .downloads
            .iter()
            .find(|one| one.id() == download && one.has_file())
            .map(|one| one.path().to_path_buf());
        match file {
            Some(file) if !file.exists() => {
                self.look_for_downloads(cx);
                false
            }
            Some(file) => {
                cx.reveal_path(&file);
                true
            }
            None => false,
        }
    }

    /// Forgets this download, which has ended, or all those that have
    /// ended. Their files stay. The profile is written, so that they do not
    /// come back.
    pub fn forget_downloads(&mut self, download: Option<DownloadId>, cx: &mut Context<Self>) {
        // What arrived of one that cannot go on any more is of no use.
        for partial in self.downloads.partials_forgotten(download) {
            let _ = std::fs::remove_file(partial);
        }
        match download {
            Some(download) => self.downloads.forget(download),
            None => self.downloads.clear(),
        }
        self.profile.save_downloads(&self.downloads);
        cx.notify();
    }

    /// Looks whether the files of the saved downloads are still where they
    /// were saved, so that the list says which are gone. Not on the
    /// windows' thread: a disk that does not answer is not waited for.
    pub fn look_for_downloads(&mut self, cx: &mut Context<Self>) {
        let files: Vec<PathBuf> = self
            .downloads
            .iter()
            .filter(|download| download.state() == DownloadState::Saved)
            .map(|download| download.path().to_path_buf())
            .collect();
        if files.is_empty() {
            return;
        }
        let looked = cx.background_executor().spawn(async move {
            let gone: HashSet<_> = files.into_iter().filter(|file| !file.exists()).collect();
            gone
        });
        cx.spawn(async move |browser, cx| {
            let gone = looked.await;
            // Fails only when the browser is closing.
            let _ = browser.update(cx, |browser, cx| {
                browser.downloads.look(|file| !gone.contains(file));
                cx.notify();
            });
        })
        .detach();
    }

    /// Writes the history and the archive to the profile, if they changed.
    pub fn save(&mut self) {
        if std::mem::take(&mut self.history_unsaved) {
            self.profile.save_history(&self.history);
        }
        if std::mem::take(&mut self.archive_unsaved) {
            self.profile.save_archive(&self.archive);
        }
    }

    /// The user asked to quit and to start again on the version that is
    /// ready.
    pub fn restart_to_update(&mut self) {
        self.restart_to_update = true;
    }

    /// The user asked to quit and to start again in safe mode, or out of
    /// it.
    pub fn restart_in_safe_mode(&mut self, safe: bool) {
        self.restart_in_safe_mode = Some(safe);
    }

    /// Whether the browser runs in safe mode: none of the user's mods and
    /// none of their changes to the keys are in force.
    pub fn is_in_safe_mode(&self) -> bool {
        self.mods.is_safe_mode()
    }

    /// Whether the user asked the browser to quit, and it is closing its
    /// windows.
    pub fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// Whether the user agreed to quit while downloads have not ended.
    pub fn downloads_agreed(&self) -> bool {
        self.quitting && self.downloads_agreed
    }

    /// The user agreed to quit while downloads have not ended.
    pub fn agree_to_stop_downloads(&mut self) {
        self.downloads_agreed = true;
    }

    /// The user stays: the browser is not quitting, nor restarting, and
    /// they are asked about their downloads again the next time.
    pub fn stay(&mut self) {
        self.quitting = false;
        self.forget_closed_windows();
        self.restart_to_update = false;
        self.restart_in_safe_mode = None;
        self.downloads_agreed = false;
    }

    /// A window opened: it is the one in front.
    pub fn window_opened(&mut self, handle: WindowHandle<Shell>, kind: WindowKind) {
        let front = self.together.next_front();
        self.windows.push(OpenWindow {
            handle,
            kind,
            front,
        });
    }

    /// A window is closing: once it is the last one, the browser ends. A
    /// normal window that closes while the browser runs on is saved no
    /// more; as it quits, every one is kept as open.
    pub fn window_closing(&mut self, handle: WindowHandle<Shell>, cx: &mut Context<Self>) {
        self.windows.retain(|open| open.handle != handle);
        self.private_pages.remove(&handle.window_id());
        self.hold_keys(handle.window_id(), Vec::new());
        self.hold_form_keys(handle.window_id(), Vec::new());
        self.follow_private_tabs();
        if self.windows.is_empty() {
            self.ended = true;
            self.ending(cx);
        } else if !self.quitting {
            self.forget_window(handle.window_id());
            self.write_session();
        }
    }

    /// Whether the last window closed: nothing is left of the browser to run.
    pub fn has_ended(&self) -> bool {
        self.ended
    }

    /// Whether `handle` is the only window left.
    pub fn is_last_window(&self, handle: WindowHandle<Shell>) -> bool {
        self.windows.iter().all(|open| open.handle == handle)
    }

    /// The windows open, the first opened first.
    fn windows(&self) -> Vec<WindowHandle<Shell>> {
        self.windows.iter().map(|open| open.handle).collect()
    }

    /// The windows of the app `id`, the first opened first.
    pub fn app_windows(&self, id: AppId) -> Vec<WindowHandle<Shell>> {
        self.windows
            .iter()
            .filter(|open| open.kind == WindowKind::App(id))
            .map(|open| open.handle)
            .collect()
    }

    /// The sites installed as apps.
    pub fn apps(&self) -> &InstalledApps {
        &self.apps
    }

    /// The icon of the app `id`, as it was drawn when it was installed.
    pub fn app_icon(&self, id: AppId) -> Option<Arc<Image>> {
        self.app_icons.get(&id).cloned()
    }

    /// Installs `app`, with the icon `drawn`: it is kept in the list, and
    /// made a program of the system. Says why it is not one, when it is
    /// not: the app opens from the browser all the same.
    pub fn install_app(
        &mut self,
        mut app: InstalledApp,
        drawn: &crate::web_app_install::Drawn,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let placed = crate::os_apps::install(
            &app,
            drawn,
            &self.profile.apps_directory(),
            self.profile.is_for_trying(),
        );
        if let Ok(shortcut) = &placed {
            app.shortcut = Some(shortcut.to_string_lossy().into_owned());
        }
        if let Some(png) = drawn.largest() {
            let icon = Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec()));
            if let Some(before) = self.app_icons.insert(app.id, icon) {
                before.remove_asset(cx);
            }
        }
        log::info!("installed the app {} ({})", app.name, app.id.name());
        self.apps.add(app);
        self.profile.save_apps(&self.apps);
        cx.notify();
        placed.map(|_| ())
    }

    /// Uninstalls the app `id`: its shortcut and its icons go, and its
    /// sign-ins, when it had its own. Its windows are the caller's to close.
    pub fn uninstall_app(&mut self, id: AppId, cx: &mut Context<Self>) -> Option<InstalledApp> {
        let app = self.apps.remove(id)?;
        self.profile.save_apps(&self.apps);
        crate::os_apps::uninstall(&app, &self.profile.apps_directory());
        if let Some(storage) = app.storage {
            self.engine.forget_storage(storage.as_u64());
        }
        if let Some(icon) = self.app_icons.remove(&id) {
            icon.remove_asset(cx);
        }
        log::info!("uninstalled the app {} ({})", app.name, id.name());
        cx.notify();
        Some(app)
    }

    /// The browser ends: what it has is kept, and the browser that takes
    /// its place is started, when the user asked to restart on a version
    /// that is ready.
    fn ending(&mut self, cx: &mut Context<Self>) {
        self.keep_partial_downloads();
        self.save();
        self.notes.update(cx, |notes, _| notes.save_now());
        self.icons.wait(ICONS_WRITTEN_WITHIN);
        self.blocking.read(cx).save();
        if std::mem::take(&mut self.restart_to_update) {
            self.updating.read(cx).start_after_quit();
        } else if let Some(safe) = self.restart_in_safe_mode.take()
            && let Err(error) = safe_mode::restart(safe)
        {
            log::error!("the browser could not be started again: {error}");
        }
    }
}

/// The keys in force: the user's changes applied to `base`, the keys of
/// the mods, but in safe mode, which leaves them out.
fn keys_in_force(settings: &Settings, mods: &ProfileMods, base: Keymap) -> Keymap {
    if mods.is_safe_mode() {
        base
    } else {
        settings.keys.applied_to(base)
    }
}

/// Has the browser follow the user's mods as soon as one of their files
/// is saved: see [`mods_watch`].
fn watch_mods(mods: &ProfileMods, cx: &mut Context<Browser>) -> Option<ModsWatch> {
    let folder = match mods.folder() {
        Ok(folder) => folder.to_path_buf(),
        Err(error) => {
            log::warn!("the folder of the mods could not be made: {error}");
            return None;
        }
    };
    let (tell, mut told) = futures::channel::mpsc::unbounded::<()>();
    let watch = mods_watch::watch(&folder, move || {
        let _ = tell.unbounded_send(());
    })?;
    cx.spawn(async move |browser, cx| {
        use futures::StreamExt as _;
        while told.next().await.is_some() {
            if browser
                .update(cx, |browser, cx| browser.reload_mods(cx))
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
    Some(watch)
}

/// Who showed a notification: the page, its tab, and the notification there.
#[derive(Clone, Debug, PartialEq)]
struct NotifiedBy {
    tab: TabId,
    page: engine::PageId,
    id: engine::NotificationId,
}

/// How a download a page asked for begins.
pub enum Begun {
    /// It is a new one, named so in the list.
    New(Option<String>),
    /// It was under way and broke: it goes on where it was going.
    TakenUp,
}

/// Starts the browser, with its windows as they were left. `launch` is what
/// it was started with: the addresses among it open in tabs of their own,
/// in the window in front. Started for an installed app, `app`, it opens
/// that app's window alone, and the others once one is asked for.
pub fn start(
    engine: Rc<Engine>,
    opened: Opened,
    app: Option<AppId>,
    launch: Vec<String>,
    cx: &mut App,
) -> Entity<Browser> {
    let browser = cx.new(|cx| Browser::new(engine, opened, cx));
    cx.set_global(Running(browser.clone()));
    crate::app_menu::show_keys(&browser.read(cx).keymap().clone(), cx);
    // The text fields of the browser's own ask for their menu: the shell
    // of their window shows it.
    fndn::on_text_field_menu(cx, |asked, window, cx| {
        if let Some(Some(shell)) = window.root::<Shell>() {
            shell.update(cx, |shell, cx| shell.field_menu_asked(asked, window, cx));
        }
    });
    match app.filter(|id| browser.read(cx).apps().get(*id).is_some()) {
        Some(id) => open_window(&browser, WindowKind::App(id), Vec::new(), cx),
        None => open_saved_windows(&browser, launch, cx),
    }
    browser
}

/// Opens a normal window on `launch`, where the user asked for one with
/// none open: the one closed last comes back, or, the browser having
/// started for an app, the windows as they were left.
pub fn open_normal_window(browser: &Entity<Browser>, launch: Vec<String>, cx: &mut App) {
    if !browser.read(cx).opened_saved_windows() {
        return open_saved_windows(browser, launch, cx);
    }
    if let Err(launch) = Browser::reopen_closed_window(browser, 0, launch, cx) {
        open_new_window(browser, None, cx);
        if !launch.is_empty() {
            open_in_front_window(browser, launch, cx);
        }
    }
}

/// How big a mini window opens: room for a page to be read, and small
/// beside the windows it opens over.
const MINI_WINDOW: (f32, f32) = (900., 650.);
/// How big the window of an installed app opens: as a program's.
const APP_WINDOW: (f32, f32) = (1100., 760.);

/// Opens a window: a normal window, a private one, or a mini window.
/// `launch` is what it opens on, as the browser is started with it.
pub fn open_window(browser: &Entity<Browser>, kind: WindowKind, launch: Vec<String>, cx: &mut App) {
    open_window_with(browser, kind, launch, None, cx).detach_and_log_err(cx);
}

/// Opens a window, a normal or a private one as it was left when
/// `restored` says how. The window is there once the task is done.
fn open_window_with(
    browser: &Entity<Browser>,
    kind: WindowKind,
    launch: Vec<String>,
    restored: Option<Restored>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Shell>>> {
    // A mini window opens in the middle of the screen the user is at:
    // the one of the window in front, or of the normal window in front.
    let mut display = None;
    let (bounds, least) = match kind {
        WindowKind::Mini | WindowKind::App(_) => {
            let (width, height) = match kind {
                WindowKind::App(_) => APP_WINDOW,
                _ => MINI_WINDOW,
            };
            let front = cx
                .active_window()
                .or_else(|| browser.read(cx).front_window().map(|handle| handle.into()));
            let display = front.and_then(|front| {
                front
                    .update(cx, |_, window, cx| {
                        window.display(cx).map(|display| display.id())
                    })
                    .ok()
                    .flatten()
            });
            (
                WindowBounds::Windowed(Bounds::centered(display, size(px(width), px(height)), cx)),
                size(px(360.), px(280.)),
            )
        }
        // A normal window opens where it was left.
        _ => {
            let (usual, least) = (size(px(1280.), px(820.)), size(px(480.), px(360.)));
            let placement = match (kind, &restored) {
                (WindowKind::Normal | WindowKind::Private, Some(restored)) => {
                    restored.placement.clone()
                }
                (WindowKind::Normal, None) => browser.read(cx).profile().window_placement(),
                _ => None,
            };
            let (bounds, on) = crate::window_placement::opening(placement, usual, least, cx);
            display = on;
            (bounds, least)
        }
    };
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: None,
            // The shell draws its own title bar.
            appears_transparent: true,
            traffic_light_position: window_controls::lights_position(),
        }),
        window_bounds: Some(bounds),
        window_min_size: Some(least),
        display_id: display,
        // On macOS the system would move the window from any press in the
        // band its title bar has, a tab's included: the shell draws that
        // band, and says itself which of its parts move the window.
        app_owns_titlebar_drag: true,
        window_background: window_background(),
        ..Default::default()
    };
    let browser = browser.clone();
    cx.open_window(options, move |window, cx| {
        if let WindowKind::Normal = kind {
            crate::window_placement::keep_size(window, bounds);
        }
        let host = HostWindow::of(window).expect("the window has a handle of its system");
        system::keep_out_of_menu_mode(window);
        if let WindowKind::App(id) = kind {
            mark_app_window(&browser, id, window, cx);
        }
        let shell = cx.new(|cx| Shell::new(browser, kind, host, restored, window, cx));
        shell.update(cx, |shell, cx| shell.launched(&launch, window, cx));
        if let WindowKind::Normal = kind {
            crate::timing::reached(crate::timing::Step::WindowOpened);
        }
        // Links dragged onto the window from a page or another program,
        // which open among its tabs, and images dragged onto its fields. A
        // mini window has no tabs to show, and has the command bar all the
        // same; the window of an app has neither.
        let drags = (!matches!(kind, WindowKind::App(_)))
            .then(|| crate::link_drop::listen(window))
            .flatten();
        if let Some(mut drags) = drags {
            use futures::StreamExt as _;
            cx.spawn({
                let shell = shell.downgrade();
                let window = window.window_handle();
                async move |cx| {
                    while let Some(drag) = drags.next().await {
                        let taken = window.update(cx, |_, window, cx| {
                            shell.update(cx, |shell, cx| shell.link_drag(drag, window, cx))
                        });
                        if !matches!(taken, Ok(Ok(()))) {
                            break;
                        }
                    }
                }
            })
            .detach();
        }
        shell
    })
}

/// What the window has behind what the shell draws. On Windows pages are
/// windows of their own under the shell's, which must let them show. On
/// macOS the toolkit sets a page's view under what it draws and opens the
/// way to it by itself, and an opaque window is what lets it give the
/// colour seen where a page has not caught up with its place.
fn window_background() -> WindowBackgroundAppearance {
    if cfg!(windows) {
        WindowBackgroundAppearance::Transparent
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// The window the page of `tab` is in. `None` when no window has it any
/// more: its tab closed, and it said its last words.
fn window_of(
    browser: &Entity<Browser>,
    page: engine::PageId,
    cx: &App,
) -> Option<WindowHandle<Shell>> {
    let tab = crate::pages::tab_of(page);
    browser
        .read(cx)
        .windows()
        .into_iter()
        .find(|handle| handle.read(cx).is_ok_and(|shell| shell.has_page_of(tab)))
}

/// Passes the extensions the engine told of on to every window.
pub fn extensions_listed(browser: &Entity<Browser>, listed: Vec<engine::Extension>, cx: &mut App) {
    browser.update(cx, |browser, _| browser.extensions = listed.clone());
    for handle in browser.read(cx).windows() {
        let listed = listed.clone();
        let _ = handle.update(cx, |shell, window, cx| {
            shell.extensions_listed(listed, window, cx)
        });
    }
}

/// What an extension's button shows may have changed: every window reads
/// it again for its page in view.
pub fn extension_actions_changed(browser: &Entity<Browser>, cx: &mut App) {
    for handle in browser.read(cx).windows() {
        let _ = handle.update(cx, |shell, window, cx| {
            shell.extension_actions_changed(window, cx)
        });
    }
}

/// What the buttons of extensions show, read for the window of `host`.
pub fn extension_actions(
    browser: &Entity<Browser>,
    host: engine::HostWindow,
    actions: Vec<(String, engine::ExtensionAction)>,
    cx: &mut App,
) {
    let windows = browser.read(cx).windows();
    for handle in windows {
        let actions = actions.clone();
        let _ = handle.update(cx, |shell, _, cx| {
            if shell.is_in(host) {
                shell.extension_actions(actions, cx);
            }
        });
    }
}

/// Opens in a tab what Chrome would have shown in a window of its own: in
/// a private window when it was in their storage, else in a normal window:
/// the one in front of them.
pub fn shown(browser: &Entity<Browser>, url: String, private: bool, cx: &mut App) {
    let front = cx.active_window().map(|window| window.window_id());
    let mut windows: Vec<_> = browser
        .read(cx)
        .windows
        .iter()
        .filter(|open| {
            open.kind
                == if private {
                    WindowKind::Private
                } else {
                    WindowKind::Normal
                }
        })
        .map(|open| open.handle)
        .collect();
    windows.sort_by_key(|handle| Some(handle.window_id()) != front);
    if let Some(handle) = windows.first() {
        let _ = handle.update(cx, |shell, window, cx| shell.show_in_tab(&url, window, cx));
    }
}

/// Passes what the engine tells of an extension's popup on to the window
/// it is over.
pub fn popup_event(
    browser: &Entity<Browser>,
    host: HostWindow,
    event: engine::PopupEvent,
    cx: &mut App,
) {
    let window = browser
        .read(cx)
        .windows()
        .into_iter()
        .find(|handle| handle.read(cx).is_ok_and(|shell| shell.is_in(host)));
    if let Some(handle) = window {
        let _ = handle.update(cx, |shell, _, cx| shell.popup_event(event, cx));
    }
}

/// Passes what a page reports on to its window. A page no window has is
/// told that no one is there to ask, when it asks: it is not left waiting.
pub fn page_event(browser: &Entity<Browser>, page: engine::PageId, event: PageEvent, cx: &mut App) {
    if let Some(handle) = window_of(browser, page, cx) {
        let _ = handle.update(cx, |shell, window, cx| {
            shell.page_event(page, event, window, cx)
        });
        return;
    }
    let engine = browser.read(cx).engine().clone();
    match event {
        PageEvent::PermissionRequested { request, .. } => {
            engine.answer_permission(request, PermissionAnswer::NotNow)
        }
        PageEvent::SignInAsked { request, .. } => engine.answer_sign_in(request, None),
        PageEvent::DialogAsked { request, .. } => {
            engine.answer_dialog(request, DialogAnswer::Dismiss)
        }
        _ => {}
    }
}

/// Passes what the engine tells of a file a page gives to keep on to the
/// window of that page. What no window is left to hear is kept in the list
/// all the same.
pub fn download_event(
    browser: &Entity<Browser>,
    download: engine::DownloadId,
    event: engine::DownloadEvent,
    cx: &mut App,
) {
    let handle = match &event {
        engine::DownloadEvent::Asked { page, .. } => window_of(browser, *page, cx),
        _ => browser.read(cx).windows().into_iter().find(|handle| {
            handle
                .read(cx)
                .is_ok_and(|shell| shell.is_downloading(download))
        }),
    };
    if let Some(handle) = handle {
        let _ = handle.update(cx, |shell, window, cx| {
            shell.download_event(download, event, window, cx)
        });
        return;
    }
    browser.update(cx, |browser, cx| match event {
        engine::DownloadEvent::Asked { name, .. } => {
            // No window holds its page: whether it was private is not
            // known, and where it came from is not kept.
            browser.download_asked(download, &name, None, cx);
        }
        engine::DownloadEvent::Received {
            bytes,
            of,
            per_second,
        } => browser.download_received(download.0, bytes, of, per_second, cx),
        engine::DownloadEvent::Paused => browser.download_halted(download.0, true, cx),
        engine::DownloadEvent::Interrupted => browser.download_halted(download.0, false, cx),
        engine::DownloadEvent::Ended(end) => {
            browser.download_ended(download.0, download_state(end), cx);
        }
    });
}

/// What the list keeps of how a download ended.
pub fn download_state(end: engine::DownloadEnd) -> DownloadState {
    match end {
        engine::DownloadEnd::Saved => DownloadState::Saved,
        engine::DownloadEnd::Cancelled => DownloadState::Cancelled,
        engine::DownloadEnd::Failed => DownloadState::Failed,
    }
}

/// Takes in how far a file fetched for the browser itself is.
pub fn saving(browser: &Entity<Browser>, fetch: FetchId, saved: u64, cx: &mut App) {
    // An agent the user installs from the settings.
    if crate::chat::agent_saving(fetch, saved) {
        return;
    }
    if Resuming::asked(fetch) {
        return browser.update(cx, |browser, cx| browser.download_going(fetch, saved, cx));
    }
    if Translations::asked(fetch) {
        let translations = browser.read(cx).translations.clone();
        return translations.update(cx, |translations, cx| translations.saving(fetch, saved, cx));
    }
    let updating = browser.read(cx).updating.clone();
    updating.update(cx, |updating, cx| updating.saving(fetch, saved, cx));
}

/// Takes in a file fetched for the browser itself, whole or not.
pub fn saved(
    browser: &Entity<Browser>,
    fetch: FetchId,
    result: Result<u64, FetchError>,
    cx: &mut App,
) {
    if crate::chat::agent_saved(fetch, result) {
        return;
    }
    if Resuming::asked(fetch) {
        return browser.update(cx, |browser, cx| {
            browser.download_went_on(fetch, result, cx)
        });
    }
    if Translations::asked(fetch) {
        let translations = browser.read(cx).translations.clone();
        return translations.update(cx, |translations, cx| translations.saved(fetch, result, cx));
    }
    let updating = browser.read(cx).updating.clone();
    updating.update(cx, |updating, cx| updating.saved(fetch, result, cx));
}

/// Takes in what the engine fetched: for the browser itself, a version or
/// one of the blocker's filter lists, or what the search engine suggests for
/// the text in the command bar of a window.
pub fn fetched(
    browser: &Entity<Browser>,
    fetch: FetchId,
    result: Result<Vec<u8>, FetchError>,
    cx: &mut App,
) {
    if !SearchSuggestions::asked(fetch) {
        let browser = browser.read(cx);
        let (updating, blocking) = (browser.updating.clone(), browser.blocking.clone());
        if Updating::asked(fetch) {
            return updating.update(cx, |updating, cx| updating.fetched(fetch, result, cx));
        }
        if Translations::asked(fetch) {
            let translations = browser.translations.clone();
            return translations.update(cx, |translations, cx| {
                translations.fetched(fetch, result, cx)
            });
        }
        if ModSharing::asked(fetch) {
            let (mods, sharing) = (browser.mods().mods().clone(), browser.mod_sharing.clone());
            return sharing.update(cx, |sharing, cx| sharing.fetched(fetch, result, &mods, cx));
        }
        return blocking.update(cx, |blocking, cx| blocking.fetched(fetch, result, cx));
    }
    // Each fetch has a number of its own: the window that asked it takes
    // the answer, and the others make nothing of it.
    for handle in browser.read(cx).windows() {
        let result = result.clone();
        let _ = handle.update(cx, |shell, _, cx| shell.search_suggested(fetch, result, cx));
    }
}

/// The browser was started, or started again while it runs, with these
/// arguments: they are the window in front's, which comes forward. With no
/// normal window open, one opens again, as the browser would start.
///
/// With the settings for it, a link no space claims opens in a mini window
/// of its own instead, while a normal window is open: one started by a
/// link opens on it.
pub fn launched(browser: &Entity<Browser>, arguments: Vec<String>, cx: &mut App) {
    // Started for an installed app: its window comes forward, or opens.
    let (app, arguments) = web_apps::read_launch(&arguments);
    if let Some(id) = app.filter(|id| browser.read(cx).apps().get(*id).is_some()) {
        return open_app(browser, id, None, cx);
    }
    let Some(handle) = browser.read(cx).front_window() else {
        return open_normal_window(browser, arguments, cx);
    };
    let mini = browser.read(cx).settings().links_from_apps == LinksFromApps::MiniWindow;
    let (to_main, to_mini): (Vec<String>, Vec<String>) = match mini {
        false => (arguments, Vec::new()),
        true => arguments.into_iter().partition(|argument| {
            match browser_core::address::of_launch(argument) {
                // A claimed site goes to its space, as it always does.
                Some(url) => handle.read(cx).is_ok_and(|shell| shell.claims(&url)),
                None => true,
            }
        }),
    };
    // With nothing for it, the window in front comes forward, as when the
    // browser is started again with nothing to open.
    if !to_main.is_empty() || to_mini.is_empty() {
        let _ = handle.update(cx, |shell, window, cx| shell.launched(&to_main, window, cx));
    }
    for argument in to_mini {
        open_window(browser, WindowKind::Mini, vec![argument], cx);
    }
}

/// Brings the window of the installed app `id` forward, on `url` when it
/// is given, or opens one: on `url`, or where the app starts.
pub fn open_app(browser: &Entity<Browser>, id: AppId, url: Option<String>, cx: &mut App) {
    let open = browser.read(cx).app_windows(id).into_iter().next();
    let launch: Vec<String> = url.into_iter().collect();
    match open {
        Some(handle) => {
            let _ = handle.update(cx, |shell, window, cx| shell.launched(&launch, window, cx));
        }
        None => open_window(browser, WindowKind::App(id), launch, cx),
    }
}

/// Has the system know `window` as one of the app `id`'s.
fn mark_app_window(browser: &Entity<Browser>, id: AppId, window: &gpui::Window, cx: &App) {
    let browser = browser.read(cx);
    if let Some(app) = browser.apps().get(id) {
        let profile = browser.profile();
        crate::os_apps::mark_window(
            window,
            app,
            &profile.apps_directory(),
            profile.is_for_trying(),
        );
    }
}

/// Closes the windows of the app `id`: it was uninstalled.
pub fn close_app_windows(browser: &Entity<Browser>, id: AppId, cx: &mut App) {
    for handle in browser.read(cx).app_windows(id) {
        let _ = handle.update(cx, |shell, window, cx| shell.close_app_window(window, cx));
    }
}

/// Opens `urls` in the normal window in front, which comes forward, or in
/// a window opened for them: what a mini window has no room for.
pub fn open_in_front_window(browser: &Entity<Browser>, urls: Vec<String>, cx: &mut App) {
    match browser.read(cx).front_window() {
        Some(handle) => {
            let _ = handle.update(cx, |shell, window, cx| shell.launched(&urls, window, cx));
        }
        None => open_normal_window(browser, urls, cx),
    }
}

/// Runs `command` in the normal window in front, which comes forward: a
/// command a mini window has no use for, about tabs or the browser's own
/// pages. With no normal window open, reopening what was closed reopens
/// the one closed last.
pub fn run_in_front_window(browser: &Entity<Browser>, command: Command, cx: &mut App) {
    match browser.read(cx).front_window() {
        Some(handle) => {
            let _ = handle.update(cx, |shell, window, cx| {
                window.activate_window();
                shell.run(command, window, cx);
            });
        }
        None if command == Command::ReopenClosedTab => {
            let _ = Browser::reopen_closed_window(browser, 0, Vec::new(), cx);
        }
        None => {}
    }
}

/// The name of the space the normal window in front shows, where a mini
/// window's page goes: `None` with no normal window open.
pub fn front_space_name(browser: &Entity<Browser>, cx: &App) -> Option<String> {
    let handle = browser.read(cx).front_window()?;
    handle
        .read(cx)
        .ok()
        .map(|shell| shell.shown_space_name().to_string())
}

/// Runs `command`, asked from the menu bar of a Mac, in the window the
/// user is in, as its keys would; with none of the browser's in front, in
/// the normal window in front. With no window open at all, a new window
/// still opens.
pub fn run_from_menu(command: Command, cx: &mut App) {
    let Some(browser) = cx.try_global::<Running>().map(|running| running.0.clone()) else {
        return;
    };
    let target = cx
        .active_window()
        .and_then(|window| window.downcast::<Shell>())
        .or_else(|| browser.read(cx).front_window());
    match (target, command) {
        (Some(handle), _) => {
            let _ = handle.update(cx, |shell, window, cx| shell.run(command, window, cx));
        }
        (None, Command::NewWindow) => open_new_window(&browser, None, cx),
        (None, Command::NewPrivateWindow) => {
            open_window(&browser, WindowKind::Private, Vec::new(), cx);
        }
        (None, _) => {}
    }
}

/// The keys of a Mac's menu bar no page receives.
fn menu_keys() -> impl Iterator<Item = engine::KeyPress> {
    crate::app_menu::reserved_keys().map(|chord| keys::press_of_chord(&chord))
}

/// The user asked for the window they are in to be closed, from the menu bar
/// of a Mac: it closes as when its own button is pressed. In a window that is
/// not the browser's own, as the developer tools', nothing closes.
pub fn close_window_from_menu(cx: &mut App) {
    let window = cx
        .active_window()
        .and_then(|window| window.downcast::<Shell>());
    if let Some(handle) = window {
        let _ = handle.update(cx, |shell, window, cx| shell.quit_asked(window, cx));
    }
}

/// The user asked the browser to quit, from the menu bar of a Mac, from its
/// icon in the Dock, or by logging out.
pub fn quit_from_menu(cx: &mut App) {
    match cx.try_global::<Running>().map(|running| running.0.clone()) {
        Some(browser) => quit(&browser, cx),
        None => cx.quit(),
    }
}

/// The user asked the browser to quit: each window closes as when its own
/// button is pressed, its pages that would lose something asked first. The
/// window the user is in is the first, and the one that asks about the
/// downloads that would stop: the others wait for the answer.
pub fn quit(browser: &Entity<Browser>, cx: &mut App) {
    browser.update(cx, |browser, _| browser.quitting = true);
    let mut windows = browser.read(cx).windows();
    if let Some(front) = cx.active_window() {
        windows.sort_by_key(|handle| handle.window_id() != front.window_id());
    }
    for handle in windows {
        let asked = handle.update(cx, |shell, window, cx| shell.quit_asked(window, cx));
        match asked {
            // The user is asked about their downloads first.
            Ok(Closing::AskingAboutDownloads) => break,
            Ok(Closing::Closed | Closing::WaitingOnPages) => {}
            Err(error) => log::error!("a window could not be asked to close: {error:#}"),
        }
    }
}

/// What became of a window asked to close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// It closed.
    Closed,
    /// Its pages were asked, and it closes once they agreed.
    WaitingOnPages,
    /// The user is asked whether to stop the downloads it would.
    AskingAboutDownloads,
}
