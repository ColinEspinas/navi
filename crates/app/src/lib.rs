//! The browser: it starts the engine and the UI toolkit, opens the main
//! window, and keeps the engine working until the last window closes.
//!
//! It is a library, run by a program: [`run`] is the whole of it. On
//! Windows, as Navi ships, the program is Chromium's sandbox launcher, which
//! runs it from `navi.dll` (see `crates/windows-dll`); elsewhere, and for
//! development, it is `navi-app`.

mod address_field;
mod agent;
mod aimed_tab;
mod app_links;
mod app_menu;
mod appearance;
mod apps_page;
mod archive_page;
mod assets;
mod author_guides;
mod autofill;
mod autofill_list;
mod autofill_page;
mod autofill_prompt;
mod blocking;
mod blocking_figures;
mod blocking_panel;
mod browser;
mod built_in_page;
mod capture;
mod capture_card;
mod chat;
mod cli;
mod clip;
mod command_bar;
mod context_menu;
mod default_browser;
mod dialog_prompt;
mod downloads_button;
mod downloads_list;
mod downloads_page;
mod extensions_panel;
mod failed_page;
mod favorites_grid;
mod feed_fetch;
mod find_bar;
mod folder_card;
mod helpers;
mod history_page;
mod installed;
mod kept_for_trying;
mod keys;
mod link_drop;
mod link_status;
mod list_popover;
mod logging;
mod login_list;
mod material;
mod media_row;
mod mod_gallery;
mod mod_install;
mod mod_sharing;
mod mod_view;
mod mods_page;
mod mods_watch;
mod navigation;
mod new_tab_page;
mod no_such_page;
mod notes;
mod notes_panel;
mod os_apps;
mod page_area;
mod page_calls;
mod page_menu;
mod pages;
mod password_prompt;
mod passwords;
mod passwords_page;
mod peek_card;
mod permission_prompt;
mod pictures;
mod privacy_report_page;
mod profile;
mod profile_mods;
mod quitting;
mod reader;
mod restyle_panel;
mod resuming;
mod row_end;
mod safe_mode;
mod screen;
mod search_suggestions;
mod sessions_page;
mod setting_row;
mod settings_page;
mod shell;
mod sidebar;
mod sidebar_folders;
mod sidebar_keys;
mod sidebar_live;
mod sign_in_prompt;
mod site_icons;
mod site_panel;
mod space_bar;
mod space_popover;
mod space_swipe;
mod stopped_page;
mod system;
mod system_menu;
mod system_notifications;
mod system_quit;
mod tab_drag;
mod tab_face;
mod tab_menu;
mod tab_name;
mod tab_strip;
mod tab_switcher;
mod timing;
mod top_bar;
mod translate_button;
mod translation;
mod update_button;
mod updating;
mod user_check;
mod user_path;
mod web_app_install;
mod welcome_page;
mod whats_new;
mod window_controls;
mod window_placement;

use blocking::Guard;
use browser::Browser;
use engine::{Config, Engine, Event, StartError};
use futures::{
    FutureExt as _, StreamExt as _,
    channel::mpsc::{self, UnboundedReceiver},
    select_biased,
};
use gpui::{App, AsyncApp, Entity};
use profile::Profile;
use profile_mods::ProfileMods;
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
use updater::{Install, Lock, NotUpdatable, QUIT_WAIT, Updates, Version};

/// The engine is given the chance to work at least this often, whether or not
/// it asked: it does not ask for everything it needs.
const ENGINE_HEARTBEAT: Duration = Duration::from_millis(33);

/// How long the toolkit is given to take the last window off the screen
/// before the engine stops.
const WINDOWS_GONE_WITHIN: Duration = Duration::from_millis(20);

/// Runs the browser, or the helper process this process was started as,
/// and says how it ended. Where Chromium's sandbox launcher started the
/// process, `engine::use_sandbox` is to be called first.
pub fn run() -> i32 {
    // Asked from a terminal, it reads and prints, and loads nothing of
    // the engine nor of the windows. A helper process of the engine is
    // started with switches only: none is taken for a subcommand.
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    if let Some(code) = cli::run(&arguments) {
        return code;
    }
    // The engine runs its helper processes from this same executable.
    if let Some(code) = engine::run_subprocess() {
        return code;
    }
    timing::begin();
    logging::init();
    // Asked for as it starts: Shift is let go soon after.
    let safe_mode = safe_mode::asked();
    if safe_mode {
        log::info!("starting in safe mode: the user's mods and keys are left out");
    }
    let profile = match Profile::open() {
        Ok(profile) => profile,
        Err(error) => {
            log::error!("the profile could not be opened: {error:#}");
            return 1;
        }
    };
    let updates = Updates::new(profile.updates_directory());
    // A profile for trying things does not change the program it runs,
    // unless an update is what is being tried.
    let install = if profile.is_for_trying() && !updating::from_elsewhere() {
        Err(NotUpdatable::Trying)
    } else {
        Install::here()
    };
    // Held for as long as the browser runs.
    let _lock = match hold_profile(&profile, &updates, &install) {
        Held::Running(lock) => lock,
        Held::HandedOver => return 0,
    };
    timing::reached(timing::Step::ProfileOpened);
    // The addresses the system gives the browser to open, on macOS: a link
    // another program opened, at the start and while it runs. They wait for
    // the window, which takes them as it takes what it was started with.
    let (give, given) = mpsc::unbounded::<Vec<String>>();
    let application = gpui_platform::application().with_assets(assets::Assets);
    application.on_open_urls(move |urls| {
        let _ = give.unbounded_send(urls);
    });
    application.run(move |cx| {
        fndn::init(cx);
        app_menu::install(cx);
        if let Err(error) = start(profile, Updating { updates, install }, safe_mode, given, cx) {
            log::error!("the browser could not start: {error:#}");
            cx.quit();
        }
    });
    0
}

/// What this start of the browser came to.
enum Held {
    /// It runs, holding its profile with the others that run on it, if it
    /// could.
    Running(Option<Lock>),
    /// It installed a version and started it: it is to end now.
    HandedOver,
}

/// Holds the profile for this browser. First, when a version fetched
/// earlier is ready and no browser runs on the profile, that version takes
/// the place of the one installed, and is started in place of this one.
fn hold_profile(
    profile: &Profile,
    updates: &Updates,
    install: &Result<Install, NotUpdatable>,
) -> Held {
    let running = Version::current();
    let ready = install.is_ok() && updates.ready(running).is_some();
    // A browser started by one that is quitting waits for it to be gone
    // before anything of it runs, a version to install or not.
    // It waits as long again for the files the one quitting had open.
    let wait = if Lock::after_quit() {
        QUIT_WAIT
    } else {
        Duration::ZERO
    };
    // Had alone, the profile has no other browser running on it.
    let alone = Lock::alone(profile.directory(), wait);
    if let (true, Some(_), Ok(install)) = (ready, &alone, install)
        && updates.install(install, running, wait).is_some()
    {
        // Let go before the new version wants it.
        drop(alone);
        install.made_known();
        match install.start(false) {
            Ok(()) => return Held::HandedOver,
            Err(error) => log::error!("the new version could not be started: {error}"),
        }
        return Held::Running(Lock::shared(profile.directory()).ok());
    }
    if let Ok(install) = install {
        install.tidy();
    }
    updates.sweep(running);
    let lock = match alone {
        Some(alone) => {
            // What the engine said in the last run is kept through this
            // one: it says why that run ended, if it ended badly.
            profile.keep_last_engine_log();
            alone.share()
        }
        None => Lock::shared(profile.directory()),
    };
    if let Err(error) = &lock {
        log::warn!("the profile could not be held: {error}");
    }
    Held::Running(lock.ok())
}

/// What keeps the browser up to date, as `main` found it.
struct Updating {
    updates: Updates,
    install: Result<Install, NotUpdatable>,
}

fn start(
    profile: Profile,
    updating: Updating,
    safe_mode: bool,
    mut given: UnboundedReceiver<Vec<String>>,
    cx: &mut App,
) -> anyhow::Result<()> {
    let settings = profile.load_settings();
    // The tools the browser runs, the password managers' and Claude Code,
    // are looked for where the user's shell finds them: its PATH is read
    // while the browser starts.
    user_path::start_reading();
    // Those who write mods find the guide of this version in their folder.
    if let Err(error) = author_guides::write(&profile.mods_directory()) {
        log::warn!("the guides for mod authors could not be written: {error}");
    }
    // The mods say which tracking parameters links lose, from the first
    // page on, and the colours of the browser, from its first frame.
    let mods = ProfileMods::open(
        profile.mods_directory(),
        &settings.mods_switched(),
        safe_mode,
    );
    let look = settings.arranged(mods.mods()).look;
    appearance::apply(
        &settings,
        &mods.mods().themes(),
        &look,
        cx.window_appearance(),
        cx,
    );

    // The engine asks the guard from its first request on, and for each
    // document it shows.
    let guard = Guard::new(&settings, Guard::ledger_in(&profile.blocker_directory()));
    let (sender, events) = mpsc::unbounded();
    let engine = match Engine::start(
        Config {
            profile_dir: profile.engine_directory(),
            look: appearance::page_look(&settings, cx),
            request_filter: Some(guard.filter()),
            hider: Some(guard.hider()),
            address_cleaner: Some(mods.cleaner()),
            styler: Some(mods.styler()),
            scripter: Some(mods.scripter()),
            block_third_party_cookies: settings.block_third_party_cookies,
            name_lookup: browser::name_lookup(&settings.secure_dns),
            keep_to_https: settings.keep_to_https,
            languages: system::languages(settings.languages),
            // A profile for trying keeps its keys in its own folder, the
            // engine's as the browser's: see `kept_for_trying`.
            system_secrets: !profile.is_for_trying(),
        },
        sender,
    ) {
        Ok(engine) => Rc::new(engine),
        // The browser that runs took what this one was started with.
        Err(StartError::AlreadyRunning) => {
            log::info!("the browser already runs: it took this start");
            cx.quit();
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    timing::reached(timing::Step::EngineStarted);
    // The browser holds its profile alone now. What a separate space left
    // behind that no space keeps, deleted while the engine held its files
    // in the last run, goes before any page opens.
    if let Some(kept) = profile.kept_storages() {
        engine::sweep_storages(&profile.engine_directory(), &kept);
    }

    let opened = browser::Opened {
        profile,
        settings,
        mods,
        guard,
        updates: updating.updates,
        install: updating.install,
    };
    // What the browser was started with: a link another program gives to
    // open, for instance, or an installed app. Other switches are the
    // engine's.
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (app, arguments) = browser_core::web_apps::read_launch(&arguments);
    let browser = browser::start(engine.clone(), opened, app, arguments, cx);
    cx.spawn({
        let browser = browser.clone();
        async move |cx| {
            while let Some(urls) = given.next().await {
                cx.update(|cx| browser::launched(&browser, urls, cx));
            }
        }
    })
    .detach();
    let mut asked_to_quit = system_quit::take();
    cx.spawn(async move |cx| {
        while asked_to_quit.next().await.is_some() {
            cx.update(browser::quit_from_menu);
        }
    })
    .detach();
    cx.spawn(async move |cx| drive_engine(engine, events, browser, cx).await)
        .detach();
    Ok(())
}

/// Lets the engine work when it asks to, passes what happens in its pages on
/// to the windows they are in, and, once the last window has closed, shuts
/// the engine down and ends the application.
///
/// The engine works here and nowhere else: between two awaits of this task,
/// which is the top of the event loop, as the engine requires.
async fn drive_engine(
    engine: Rc<Engine>,
    mut events: UnboundedReceiver<Event>,
    browser: Entity<Browser>,
    cx: &mut AsyncApp,
) {
    let executor = cx.background_executor().clone();
    let mut pump_at = Instant::now();
    loop {
        let mut timer = executor
            .timer(pump_at.saturating_duration_since(Instant::now()))
            .fuse();
        select_biased! {
            event = events.next() => match event {
                Some(Event::Wake { delay }) => pump_at = pump_at.min(Instant::now() + delay),
                Some(Event::Page(page, event)) => {
                    cx.update(|cx| browser::page_event(&browser, page, event, cx));
                }
                Some(Event::Download(download, event)) => {
                    cx.update(|cx| browser::download_event(&browser, download, event, cx));
                }
                Some(Event::Launched { arguments }) => {
                    cx.update(|cx| browser::launched(&browser, arguments, cx));
                }
                Some(Event::Shown { url, private }) => {
                    cx.update(|cx| browser::shown(&browser, url, private, cx));
                }
                Some(Event::Extensions(listed)) => {
                    cx.update(|cx| browser::extensions_listed(&browser, listed, cx));
                }
                Some(Event::ExtensionActionChanged(_)) => {
                    cx.update(|cx| browser::extension_actions_changed(&browser, cx));
                }
                Some(Event::ExtensionActions { host, actions }) => {
                    cx.update(|cx| browser::extension_actions(&browser, host, actions, cx));
                }
                Some(Event::Popup(host, event)) => {
                    cx.update(|cx| browser::popup_event(&browser, host, event, cx));
                }
                Some(Event::Saving(fetch, saved)) => {
                    cx.update(|cx| browser::saving(&browser, fetch, saved, cx));
                }
                Some(Event::Saved(fetch, result)) => {
                    cx.update(|cx| browser::saved(&browser, fetch, result, cx));
                }
                Some(Event::Fetched(fetch, result)) => {
                    cx.update(|cx| browser::fetched(&browser, fetch, result, cx));
                }
                Some(Event::ImageOfPage(read, image)) => pictures::answered(read, image),
                // The views of mods and the chat send requests of their own.
                Some(Event::Answered(fetch, result)) => {
                    if !chat::answered(fetch, &result) && !feed_fetch::answered(fetch, &result) {
                        cx.update(|cx| mod_view::answered(fetch, result, cx));
                    }
                }
                // Only the chat's requests are streamed.
                Some(Event::Received(fetch, status, bytes)) => {
                    chat::received(fetch, status, bytes);
                }
                // The tools of AI agents call the developer tools, and so
                // do the restyle panel and reader view, under numbers of
                // their own.
                Some(Event::DevToolsAnswered(call, result)) => {
                    if page_calls::is_ours(call) {
                        page_calls::answered(call, result);
                    } else {
                        agent::driver::answered(call, result);
                    }
                }
                Some(Event::Cleared(id)) => cx.update(|cx| browser::cleared(&browser, id, cx)),
                None => break,
            },
            _ = timer => {
                engine.pump();
                pump_at = Instant::now() + ENGINE_HEARTBEAT;
            }
        }
        if cx.update(|cx| browser.read(cx).has_ended()) {
            break;
        }
    }
    // The toolkit takes a window off the screen from a task of its own. The
    // engine keeps this thread to itself as it stops, which can take seconds
    // with a page that hangs: the last window goes first, and is not left
    // there frozen.
    executor.timer(WINDOWS_GONE_WITHIN).await;
    // What the settings have cleared as the browser quits is, before the
    // engine goes.
    let clearing = cx.update(|cx| browser.update(cx, |browser, _| browser.clear_at_quit()));
    match clearing {
        Some(clearing) => {
            if engine.shut_down_clearing(clearing) {
                cx.update(|cx| browser.read(cx).cleared_at_quit());
            }
        }
        None => engine.shut_down(),
    }
    // On macOS the process ends here, as CEF expects of one it has shut
    // down. Quitting the toolkit's way has AppKit run the system's loop
    // again first, to save the windows' state, and a timer the engine left
    // on it then fires into what the engine has freed: the browser crashed
    // on its way out. All the browser keeps is written by now.
    #[cfg(target_os = "macos")]
    std::process::exit(0);
    #[cfg(not(target_os = "macos"))]
    cx.update(|cx| cx.quit());
}
