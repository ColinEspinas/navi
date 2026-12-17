//! The browser's executable: it starts the engine and the UI toolkit, opens
//! the window, and keeps the engine working until the window closes.

// No terminal window alongside the browser's own, outside development.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod address_field;
mod app_links;
mod app_menu;
mod appearance;
mod blocking;
mod blocking_figures;
mod blocking_panel;
mod command_bar;
mod context_menu;
mod dialog_prompt;
mod downloads_panel;
mod failed_page;
mod find_bar;
mod history_page;
mod keys;
mod logging;
mod navigation;
mod new_tab_page;
mod page_area;
mod page_menu;
mod pages;
mod peek_card;
mod permission_prompt;
mod profile;
mod profile_mods;
mod quitting;
mod search_suggestions;
mod setting_row;
mod settings_page;
mod shell;
mod sidebar;
mod sign_in_prompt;
mod stopped_page;
mod system;
mod system_menu;
mod tab_drag;
mod tab_face;
mod tab_menu;
mod tab_strip;
mod top_bar;
mod window_controls;

use blocking::Guard;
use engine::{Config, Engine, Event, HostWindow, StartError};
use futures::{
    FutureExt as _, StreamExt as _,
    channel::mpsc::{self, UnboundedReceiver},
    select_biased,
};
use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, TaskExt as _, TitlebarOptions,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowOptions, px, size,
};
use profile::Profile;
use profile_mods::ProfileMods;
use shell::{Opened, Shell};
use std::{
    process::ExitCode,
    rc::Rc,
    time::{Duration, Instant},
};

/// The engine is given the chance to work at least this often, whether or not
/// it asked: it does not ask for everything it needs.
const ENGINE_HEARTBEAT: Duration = Duration::from_millis(33);

fn main() -> ExitCode {
    // The engine runs its helper processes from this same executable.
    if let Some(code) = engine::run_subprocess() {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    logging::init();
    let profile = match Profile::open() {
        Ok(profile) => profile,
        Err(error) => {
            log::error!("the profile could not be opened: {error:#}");
            return ExitCode::FAILURE;
        }
    };
    gpui_platform::application()
        .with_assets(fndn::Assets)
        .run(move |cx| {
            fndn::init(cx);
            app_menu::install(cx);
            if let Err(error) = start(profile, cx) {
                log::error!("the browser could not start: {error:#}");
                cx.quit();
            }
        });
    ExitCode::SUCCESS
}

fn start(profile: Profile, cx: &mut App) -> anyhow::Result<()> {
    let settings = profile.load_settings();
    appearance::apply(&settings, cx.window_appearance(), cx);

    // The engine asks the guard from its first request on, and for each
    // document it shows.
    let guard = Guard::new(&settings, Guard::ledger_in(&profile.blocker_directory()));
    // The mods say which tracking parameters links lose, from the first
    // page on.
    let mods = ProfileMods::open(profile.mods_directory(), settings.mods_off());
    let (sender, events) = mpsc::unbounded();
    let engine = match Engine::start(
        Config {
            profile_dir: profile.engine_directory(),
            look: appearance::page_look(&settings, cx),
            request_filter: Some(guard.filter()),
            hider: Some(guard.hider()),
            address_cleaner: Some(mods.cleaner()),
            block_third_party_cookies: settings.block_third_party_cookies,
            languages: system::languages(settings.languages),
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

    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: None,
            // The shell draws its own title bar.
            appears_transparent: true,
            traffic_light_position: window_controls::lights_position(),
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1280.), px(820.)),
            cx,
        ))),
        window_min_size: Some(size(px(480.), px(360.))),
        // On macOS the system would move the window from any press in the
        // band its title bar has, a tab's included: the shell draws that
        // band, and says itself which of its parts move the window.
        app_owns_titlebar_drag: true,
        window_background: window_background(),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let host = HostWindow::of(window).expect("the window has a handle of its system");
        system::keep_out_of_menu_mode(window);
        let opened = Opened {
            profile,
            settings,
            mods,
            guard,
        };
        let shell = cx.new(|cx| Shell::new(engine.clone(), host, opened, window, cx));
        // What the browser was started with: a link another program gives
        // to open, for instance. Switches are the engine's.
        let arguments: Vec<String> = std::env::args()
            .skip(1)
            .filter(|argument| !argument.starts_with("--"))
            .collect();
        shell.update(cx, |shell, cx| shell.launched(&arguments, window, cx));
        cx.spawn({
            let shell = shell.downgrade();
            let window = window.window_handle();
            async move |cx| drive_engine(engine, events, shell, window, cx).await
        })
        .detach();
        shell
    })
    .detach_and_log_err(cx);
    Ok(())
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

/// Lets the engine work when it asks to, passes what happens in its pages on
/// to the shell, and, once the window has closed, shuts the engine down and
/// ends the application.
///
/// The engine works here and nowhere else: between two awaits of this task,
/// which is the top of the event loop, as the engine requires.
async fn drive_engine(
    engine: Rc<Engine>,
    mut events: UnboundedReceiver<Event>,
    shell: WeakEntity<Shell>,
    window: AnyWindowHandle,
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
                    let delivered = window.update(cx, |_, window, cx| {
                        shell.update(cx, |shell, cx| shell.page_event(page, event, window, cx))
                    });
                    if !matches!(delivered, Ok(Ok(()))) {
                        break;
                    }
                }
                Some(Event::Download(download, event)) => {
                    let delivered = window.update(cx, |_, window, cx| {
                        shell.update(cx, |shell, cx| {
                            shell.download_event(download, event, window, cx);
                        })
                    });
                    if !matches!(delivered, Ok(Ok(()))) {
                        break;
                    }
                }
                Some(Event::Launched { arguments }) => {
                    let delivered = window.update(cx, |_, window, cx| {
                        shell.update(cx, |shell, cx| shell.launched(&arguments, window, cx))
                    });
                    if !matches!(delivered, Ok(Ok(()))) {
                        break;
                    }
                }
                Some(Event::Fetched(fetch, result)) => {
                    let delivered =
                        shell.update(cx, |shell, cx| shell.fetched(fetch, result, cx));
                    if delivered.is_err() {
                        break;
                    }
                }
                None => break,
            },
            _ = timer => {
                engine.pump();
                pump_at = Instant::now() + ENGINE_HEARTBEAT;
                if window.update(cx, |_, _, _| ()).is_err() {
                    break;
                }
            }
        }
    }
    engine.shut_down();
    cx.update(|cx| cx.quit());
}
