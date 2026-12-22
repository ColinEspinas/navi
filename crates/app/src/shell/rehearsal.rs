//! A rehearsal: the window plays a script and writes what it draws, for the
//! pictures and the clips of the "What's new" page, and to look at a motion
//! a frame at a time.
//!
//! Only a build with the feature `rehearsal` has it, which no release is
//! made with: `cargo build -p browser --features rehearsal`. Started with
//! `NAVI_REHEARSE=<script>`, it plays the script in its first window and
//! writes to `NAVI_REHEARSE_OUT`, or beside the script. The frames are
//! GPUI's own, with nothing of the screen: no other window shows in them,
//! and neither does a page, which the engine draws in a view of its own
//! (see docs/whats-new-media.md for putting one back). A window behind
//! others is not drawn, so it has to stay in front as it plays.
//!
//! The pointer and the fingers of a script are the window's alone: the
//! system's pointer does not move, but for `touch`. A step per line, `#` before a comment;
//! places and sizes in points from the window's top left corner; tabs
//! counted from 0 in the space shown, folders and groups from 0 in the
//! order of their rows.
//!
//! ```text
//! size <width> <height>          the window's
//! run <command>                  one of browser_core::Command, as toggle-chat
//! open <url> | activate <tab> | pin <tab> | rename <tab> <name…>
//! group <tab> <tab>… | toggle <folder> | edit <folder>
//! folder <folder> <icon> <color> <name…>
//! space <icon> <color> <name…>   a new one, gone to
//! goto <space>                   counted from 0, at once
//! plays <tab> <title…> [| <artist…>]
//! download <host> <KB> <percent> <name…>, then `downloads` for their card
//! extension <picture> <badge|-> <name…>   one that is pinned, its icon beside the
//!                                script, then `extensions` for their card
//! engine <bang>                  what is searched on, as g
//! logins <file>                  those of a file beside the script are kept on this
//!                                device: invented ones, in Chrome's columns
//! nobar                          closes the command bar
//! light | dark
//! glass <clear|balanced|subtle>  the window is translucent, under this tint
//! search [<text…>]               the command bar, with this typed in it
//! carried | image <file>         an image is held over the bar, then let go
//!                                there; the file is beside the script
//! move <x> <y> [<ms>] | down | up
//! swipe <dx> <ms>                two fingers sideways, where the pointer is
//! scroll <dy> <ms>               what is under the pointer goes down by so much
//! key <keystroke>                as tab, or cmd-t
//! crop <x> <y> <width> <height>  what is written of the frames from here on
//! shot <name>                    one frame, as <name>.png
//! screen <name> [<around>]       the whole window with its page, whatever `crop` says;
//!                                with so much of what is around and behind it
//! record <name> <ms>             the frames of the steps after it, in <name>/
//! turn <screen>                  from here on the frames recorded are over this one
//!                                of the `screen`s, for `clip`
//! touch                          a click of the system's own where the pointer is, for
//!                                what is in a page: only in a window that is in front
//! wait <ms> | quit
//! ```
//!
//! A recorded frame is named with when it was drawn, and where the pointer
//! was in it: `012-0208ms-340x96.png`, for scripts/whats-new/media.py.

use super::Shell;
use crate::{
    command_bar::Listing, link_drop::ImageZone, pictures::Given, sidebar_folders::FolderAsk,
};
use browser_core::{
    Command, FolderId, OutlineRow, Placement, SpaceColor, SpaceIcon, TabId,
    settings::{Appearance, Tint},
};
use engine::{Extension, ExtensionAction, Media};
use gpui::{
    AsyncWindowContext, Context, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, ScrollEvent, ScrollSource,
    TouchPhase, WeakEntity, Window, point, px, size,
};
use image::RgbaImage;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// The shortest between two frames of a recording: 60 a second at most.
/// Every frame of a faster display would be read back from the graphics
/// card, which slows down the motion being recorded.
const APART: Duration = Duration::from_millis(15);
/// How often a script's pointer moves.
const STEP: Duration = Duration::from_millis(8);

/// A frame of a recording: when it was drawn, and where the pointer was.
type Drawn = (Duration, (i32, i32), RgbaImage);

struct Recording {
    name: String,
    began: Instant,
    lasts: Duration,
    frames: Vec<Drawn>,
    /// The pages under the frames, each from when.
    pages: Vec<(String, Duration)>,
}

/// What is being written of the frames drawn.
#[derive(Default)]
struct Camera {
    started: bool,
    out: PathBuf,
    /// What is kept of a frame, in points: x, y, width and height.
    crop: Option<[f32; 4]>,
    pointer: Point<Pixels>,
    /// The folder of the script.
    beside: PathBuf,
    /// The left button is held.
    pressed: bool,
    /// One frame to write, under this name.
    shot: Option<String>,
    recording: Option<Recording>,
    /// The page the next recording starts over.
    page: Option<String>,
}

/// How many recordings are still being written.
static WRITING: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The extensions of the script, with what their buttons show.
    static REHEARSED: RefCell<Vec<(Extension, ExtensionAction)>> = const { RefCell::new(Vec::new()) };
    static CAMERA: RefCell<Camera> = RefCell::new(Camera::default());
}

/// Called as the shell draws: starts the script the first time, and keeps
/// the frame last drawn when one is asked for.
pub(super) fn frame(window: &mut Window, cx: &mut Context<Shell>) {
    let Ok(script) = std::env::var("NAVI_REHEARSE") else {
        return;
    };
    if CAMERA.with_borrow_mut(|camera| !std::mem::replace(&mut camera.started, true)) {
        begin(Path::new(&script), window, cx);
    }
    let shot = CAMERA.with_borrow_mut(|camera| camera.shot.take());
    if let Some(name) = shot
        && let Some(image) = drawn(window)
    {
        write(
            &image,
            &CAMERA.with_borrow(|camera| camera.out.join(format!("{name}.png"))),
        );
    }
    let now = Instant::now();
    let due = CAMERA.with_borrow(|camera| {
        camera.recording.as_ref().map(|recording| {
            let last = recording
                .frames
                .last()
                .map(|(at, ..)| recording.began + *at);
            last.is_none_or(|last| now.duration_since(last) >= APART)
        })
    });
    if due == Some(true)
        && let Some(image) = drawn(window)
    {
        CAMERA.with_borrow_mut(|camera| {
            let scale = window.scale_factor();
            let [x, y, ..] = camera.crop.unwrap_or_default();
            let at = |place: Pixels, from: f32| ((f32::from(place) - from) * scale) as i32;
            let pointer = (at(camera.pointer.x, x), at(camera.pointer.y, y));
            if let Some(recording) = &mut camera.recording {
                let when = now.duration_since(recording.began);
                recording.frames.push((when, pointer, image));
            }
        });
    }
    let done = CAMERA.with_borrow_mut(|camera| {
        camera
            .recording
            .take_if(|recording| now.duration_since(recording.began) >= recording.lasts)
    });
    if let Some(recording) = done {
        keep(recording);
    } else if due.is_some() {
        window.request_animation_frame();
    }
}

/// The frame the window drew last, cropped.
fn drawn(window: &Window) -> Option<RgbaImage> {
    let image = window
        .render_to_image()
        .inspect_err(|error| eprintln!("rehearsal: no image: {error}"))
        .ok()?;
    let Some(crop) = CAMERA.with_borrow(|camera| camera.crop) else {
        return Some(image);
    };
    let [x, y, width, height] = crop.map(|side| (side * window.scale_factor()) as u32);
    Some(image::imageops::crop_imm(&image, x, y, width, height).to_image())
}

/// Writes the whole window with its page, which the frames lack, with the
/// system's own tool. It is asked for by its number and not by its place, so
/// that nothing lying over it is in the picture.
#[cfg(target_os = "macos")]
fn screen(name: &str, around: f32, window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.as_ptr().cast::<objc2::runtime::AnyObject>();
    // SAFETY: the view is alive as long as its window, and this is the main
    // thread, which is the one that may ask.
    let number: isize = unsafe {
        let native: *mut objc2::runtime::AnyObject = objc2::msg_send![view, window];
        if native.is_null() {
            return;
        }
        objc2::msg_send![native, windowNumber]
    };
    let path = CAMERA.with_borrow(|camera| camera.out.join(format!("{name}.png")));
    // What is behind a translucent window is in a picture of its place alone:
    // the system draws it there, and not in the window.
    let place = window.bounds();
    let side = |at: Pixels, by: f32| f32::from(at) + by;
    let (part, tells) = match around > 0. {
        false => (format!("-l{number}"), "-o"),
        true => (
            format!(
                "-R{},{},{},{}",
                side(place.origin.x, -around),
                side(place.origin.y, -around),
                side(place.size.width, 2. * around),
                side(place.size.height, 2. * around)
            ),
            "-x",
        ),
    };
    let taken = std::process::Command::new("screencapture")
        .args(["-x", tells, &part])
        .arg(&path)
        .spawn();
    match taken {
        Ok(_) => eprintln!("rehearsal: the window goes to {}", path.display()),
        Err(error) => eprintln!("rehearsal: no screencapture: {error}"),
    }
}

#[cfg(not(target_os = "macos"))]
fn screen(_name: &str, _around: f32, _window: &Window) {
    eprintln!("rehearsal: the window with its page is only taken on a Mac");
}

/// Clicks with the system's pointer where the script's is. A page is drawn in
/// a view of its own, which hears the system alone, and tells what the user
/// did from what a script made up.
fn touch(window: &Window) {
    if !window.is_window_active() {
        return eprintln!("rehearsal: the window is not in front, nothing is clicked");
    }
    let at = window.bounds().origin + CAMERA.with_borrow(|camera| camera.pointer);
    let (x, y) = (f32::from(at.x) as i32, f32::from(at.y) as i32);
    let clicked = std::process::Command::new("cliclick")
        .arg(format!("c:{x},{y}"))
        .spawn();
    if let Err(error) = clicked {
        eprintln!("rehearsal: no cliclick: {error}");
    }
}

fn write(image: &RgbaImage, path: &Path) {
    match image.save(path) {
        Ok(()) => eprintln!("rehearsal: wrote {}", path.display()),
        Err(error) => eprintln!("rehearsal: {}: {error}", path.display()),
    }
}

/// Writes the frames of a recording, away from the window's thread.
fn keep(recording: Recording) {
    let folder = CAMERA.with_borrow(|camera| camera.out.join(&recording.name));
    WRITING.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        // One made before under this name would leave its frames among
        // these.
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::create_dir_all(&folder);
        if !recording.pages.is_empty() {
            let pages: String = recording
                .pages
                .iter()
                .map(|(page, at)| format!("{page}.png@{}\n", at.as_millis()))
                .collect();
            if let Err(error) = std::fs::write(folder.join("pages.txt"), pages) {
                eprintln!("rehearsal: {error}");
            }
        }
        let count = recording.frames.len();
        for (index, (at, (x, y), image)) in recording.frames.into_iter().enumerate() {
            let name = format!("{index:03}-{:04}ms-{x}x{y}.png", at.as_millis());
            if let Err(error) = image.save(folder.join(name)) {
                eprintln!("rehearsal: {error}");
            }
        }
        eprintln!("rehearsal: wrote {count} frames to {}", folder.display());
        WRITING.fetch_sub(1, Ordering::SeqCst);
    });
}

fn begin(script: &Path, window: &mut Window, cx: &mut Context<Shell>) {
    let out = std::env::var("NAVI_REHEARSE_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| script.parent().map(PathBuf::from).unwrap_or_default());
    let _ = std::fs::create_dir_all(&out);
    CAMERA.with_borrow_mut(|camera| {
        camera.out = out;
        camera.beside = script.parent().map(PathBuf::from).unwrap_or_default();
    });
    let steps: Vec<String> = std::fs::read_to_string(script)
        .inspect_err(|error| eprintln!("rehearsal: {}: {error}", script.display()))
        .unwrap_or_default()
        .lines()
        .map(|line| line.split('#').next().unwrap_or("").trim().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    cx.spawn_in(window, async move |shell, cx| {
        for step in steps {
            play(&step, &shell, cx).await;
        }
    })
    .detach();
}

async fn play(step: &str, shell: &WeakEntity<Shell>, cx: &mut AsyncWindowContext) {
    let words: Vec<&str> = step.split_whitespace().collect();
    let number = |at: usize| -> f32 {
        words
            .get(at)
            .and_then(|word| word.parse().ok())
            .unwrap_or_default()
    };
    let ms = |at: usize| Duration::from_millis(number(at) as u64);
    let wait = match words[0] {
        "wait" => ms(1),
        "crop" => {
            let crop = [number(1), number(2), number(3), number(4)];
            CAMERA.with_borrow_mut(|camera| camera.crop = Some(crop));
            Duration::ZERO
        }
        "record" => {
            CAMERA.with_borrow_mut(|camera| {
                let first = camera.page.take().map(|page| (page, Duration::ZERO));
                camera.recording = Some(Recording {
                    name: words.get(1).unwrap_or(&"clip").to_string(),
                    began: Instant::now(),
                    lasts: ms(2),
                    frames: Vec::new(),
                    pages: first.into_iter().collect(),
                })
            });
            let _ = shell.update_in(cx, |_, window, _| window.refresh());
            // The steps after it are what it records.
            Duration::from_millis(16)
        }
        "touch" => {
            let _ = cx.update(|window, _| touch(window));
            Duration::from_millis(60)
        }
        "turn" => {
            let page = words.get(1).unwrap_or(&"").to_string();
            CAMERA.with_borrow_mut(|camera| match &mut camera.recording {
                Some(recording) => recording.pages.push((page, recording.began.elapsed())),
                None => camera.page = Some(page),
            });
            Duration::ZERO
        }
        "shot" => {
            let name = words.get(1).unwrap_or(&"shot").to_string();
            CAMERA.with_borrow_mut(|camera| camera.shot = Some(name));
            let _ = shell.update_in(cx, |_, window, _| window.refresh());
            Duration::from_millis(120)
        }
        "screen" => {
            let name = words.get(1).unwrap_or(&"screen").to_string();
            let _ = cx.update(|window, _| screen(&name, number(2), window));
            Duration::from_millis(900)
        }
        "move" => return glide(point(px(number(1)), px(number(2))), ms(3), cx).await,
        "down" | "up" => {
            press(words[0] == "down", cx);
            Duration::from_millis(16)
        }
        "swipe" => return swipe(point(px(1.), px(0.)), number(1), ms(2), cx).await,
        "scroll" => return swipe(point(px(0.), px(1.)), -number(1), ms(2), cx).await,
        "key" => {
            // Kept for good, as GPUI asks for: a few bytes, in a rehearsal.
            let key: &'static str = words.get(1).unwrap_or(&"").to_string().leak();
            match gpui::Keystroke::parse(key) {
                Ok(key) => {
                    let _ = cx.update(|window, cx| {
                        window.dispatch_keystroke(key.clone(), cx);
                        // A focused button is pressed as the key comes up.
                        let up = gpui::KeyUpEvent { keystroke: key };
                        window.dispatch_event(up.to_platform_input(), cx);
                    });
                }
                Err(error) => eprintln!("rehearsal: {error}"),
            }
            Duration::from_millis(16)
        }
        "quit" => {
            // The last recording ends, and is written.
            loop {
                let busy = CAMERA.with_borrow(|camera| camera.recording.is_some())
                    || WRITING.load(Ordering::SeqCst) > 0;
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if !busy {
                    std::process::exit(0);
                }
            }
        }
        _ => {
            let _ = shell.update_in(cx, |shell, window, cx| {
                if shell.rehearse(&words, window, cx).is_none() {
                    eprintln!("rehearsal: {step:?} is no step, or names nothing there");
                }
                shell.settle(window, cx);
                window.refresh();
            });
            Duration::from_millis(60)
        }
    };
    cx.background_executor().timer(wait).await;
}

/// How far along a hand is, from 0 to 1: it sets off and slows down.
fn eased(along: f32) -> f32 {
    along * along * (3. - 2. * along)
}

/// Moves the script's pointer to `to`, over `lasts`.
async fn glide(to: Point<Pixels>, lasts: Duration, cx: &mut AsyncWindowContext) {
    let from = CAMERA.with_borrow(|camera| camera.pointer);
    let began = Instant::now();
    loop {
        let along = match lasts.is_zero() {
            true => 1.,
            false => (began.elapsed().as_secs_f32() / lasts.as_secs_f32()).min(1.),
        };
        let at = point(
            from.x + (to.x - from.x) * eased(along),
            from.y + (to.y - from.y) * eased(along),
        );
        let pressed = CAMERA.with_borrow_mut(|camera| {
            camera.pointer = at;
            camera.pressed
        });
        let _ = cx.update(|window, cx| {
            let moved = MouseMoveEvent {
                position: at,
                pressed_button: pressed.then_some(MouseButton::Left),
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(moved.to_platform_input(), cx);
        });
        if along >= 1. {
            return;
        }
        cx.background_executor().timer(STEP).await;
    }
}

/// Presses the left button where the pointer is, or lets go of it.
fn press(down: bool, cx: &mut AsyncWindowContext) {
    let position = CAMERA.with_borrow_mut(|camera| {
        camera.pressed = down;
        camera.pointer
    });
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let event = match down {
        true => MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
        false => MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        }
        .to_platform_input(),
    };
    let _ = cx.update(|window, cx| window.dispatch_event(event, cx));
}

/// Two fingers go `dx` points sideways over `lasts`, then lift.
async fn swipe(way: Point<Pixels>, far: f32, lasts: Duration, cx: &mut AsyncWindowContext) {
    let scroll = |phase: TouchPhase, by: f32, cx: &mut AsyncWindowContext| {
        let position = CAMERA.with_borrow(|camera| camera.pointer);
        let event = ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(way * by),
            modifiers: Modifiers::default(),
            touch_phase: phase,
            source: ScrollSource::Pointer,
        };
        let _ = cx.update(|window, cx| window.dispatch_event(event.to_platform_input(), cx));
    };
    scroll(TouchPhase::Started, 0., cx);
    let (began, mut gone) = (Instant::now(), 0.);
    while gone != far {
        cx.background_executor().timer(STEP).await;
        let along = (began.elapsed().as_secs_f32() / lasts.as_secs_f32().max(0.001)).min(1.);
        let to = far * eased(along);
        scroll(TouchPhase::Moved, to - gone, cx);
        gone = to;
    }
    scroll(TouchPhase::Ended, 0., cx);
}

impl Shell {
    fn rehearsed_tab(&self, word: &str) -> Option<TabId> {
        let index: usize = word.parse().ok()?;
        self.session
            .shown_space()
            .tabs()
            .get(index)
            .map(|tab| tab.id())
    }

    fn rehearsed_folder(&self, word: &str) -> Option<FolderId> {
        let index: usize = word.parse().ok()?;
        let outline = self.outline();
        outline
            .pinned
            .iter()
            .chain(&outline.groups)
            .filter_map(|row| match row {
                OutlineRow::Folder { folder, .. } => Some(folder.id()),
                OutlineRow::Tab { .. } => None,
            })
            .nth(index)
    }

    /// A file named `name`, of `size` bytes, so much of which came from
    /// `host`: all of it, or on its way.
    fn rehearse_download(
        &mut self,
        host: &str,
        name: &str,
        size: u64,
        percent: u64,
        cx: &mut Context<Self>,
    ) {
        // Far from the engine's own, which count from 1.
        static NEXT: AtomicUsize = AtomicUsize::new(9_000);
        let id = NEXT.fetch_add(1, Ordering::SeqCst) as u32;
        self.browser.update(cx, |browser, cx| {
            let from = Some(format!("https://{host}/{name}"));
            browser.download_asked(engine::DownloadId(id), name, from, cx);
            let came = size * percent.min(100) / 100;
            browser.download_received(id, came, Some(size), size / 40, cx);
            if percent >= 100 {
                // The card says so of a file that is not there.
                let path = browser.downloads().iter().next().map(|one| one.path());
                if let Some(path) = path {
                    let _ = path.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(path, []);
                }
                browser.download_ended(id, browser_core::downloads::DownloadState::Saved, cx);
            }
        });
    }

    /// An extension that is on and pinned, after those there are. Its button
    /// has `badge` over it, but for `-`.
    fn rehearse_extension(
        &mut self,
        icon: &str,
        badge: &str,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let icon = CAMERA.with_borrow(|camera| camera.beside.join(icon));
        let mut settings = self.browser.read(cx).settings().clone();
        settings.set_extension_pinned(&name, true);
        self.change_settings(settings, cx);
        REHEARSED.with_borrow_mut(|rehearsed| {
            let action = ExtensionAction {
                title: name.clone(),
                badge: badge.trim_matches('-').to_string(),
                badge_color: Some(0xffd9_3a4a),
                badge_text_color: Some(0xffff_ffff),
                enabled: true,
                icon: std::fs::read(&icon).ok().map(Arc::new),
            };
            rehearsed.push((
                Extension {
                    id: name.clone(),
                    name,
                    icon: Some(icon),
                    popup: None,
                    options: None,
                    enabled: true,
                    in_private: false,
                    split_in_private: false,
                    changes_privacy: false,
                    overrides: Vec::new(),
                },
                action,
            ));
            let listed = rehearsed.iter().map(|(one, _)| one.clone()).collect();
            self.extensions.set_listed(listed);
            // The engine, which knows none of them, is not to be asked what
            // they show.
            let page = self.session.in_view_id().map(crate::pages::page_of);
            let _ = self.extensions.actions_to_read(page, 2.);
            let shown =
                |(one, action): &(Extension, ExtensionAction)| (one.id.clone(), action.clone());
            self.extensions
                .take_actions(rehearsed.iter().map(shown).collect());
        });
    }

    /// Does one step on the shell. `None` when it is not one, or names a
    /// tab, a folder, an icon or a command there is not.
    fn rehearse(
        &mut self,
        words: &[&str],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let first = words.get(1).copied().unwrap_or_default();
        let rest = |from: usize| words.get(from..).unwrap_or_default().join(" ");
        match words[0] {
            "size" => {
                let side = |at: usize| words.get(at)?.parse::<f32>().ok().map(px);
                window.resize(size(side(1)?, side(2)?));
            }
            "run" => self.run(Command::named(first)?, window, cx),
            "open" => {
                self.session.open(first.to_string(), Placement::End, false);
            }
            "activate" => self.session.activate(self.rehearsed_tab(first)?),
            "pin" => self.session.pin(self.rehearsed_tab(first)?),
            "rename" => {
                let tab = self.rehearsed_tab(first)?;
                self.session.rename_tab(tab, &rest(2));
            }
            "group" => {
                let tabs: Vec<TabId> = words[1..]
                    .iter()
                    .filter_map(|word| self.rehearsed_tab(word))
                    .collect();
                self.group_tabs(&tabs, cx);
                // Named by its step, not in its row.
                self.on_folder(FolderAsk::Renamed(false), window, cx);
            }
            "toggle" => {
                let folder = self.rehearsed_folder(first)?;
                self.on_folder(FolderAsk::Toggle(folder), window, cx);
            }
            "edit" => self.edit_folder(self.rehearsed_folder(first)?, cx),
            "folder" => {
                let folder = self.rehearsed_folder(first)?;
                let icon = SpaceIcon::from_name(words.get(2)?);
                let color = SpaceColor::from_name(words.get(3)?);
                self.session.mark_folder(folder, icon, color);
                self.session.rename_folder(folder, &rest(4));
            }
            "space" => {
                let (icon, color) = (SpaceIcon::from_name(first)?, words.get(2)?);
                let color = SpaceColor::from_name(color);
                let space = self.session.add_space(rest(3), icon, color)?;
                self.session.show_space(space);
            }
            "goto" => {
                let index: usize = first.parse().ok()?;
                let space = self.session.spaces().get(index)?.id();
                self.session.show_space(space);
            }
            "plays" => {
                let tab = self.rehearsed_tab(first)?;
                let said = rest(2);
                let (title, artist) = match said.split_once('|') {
                    Some((title, artist)) => (title.trim(), Some(artist.trim().to_string())),
                    None => (said.as_str(), None),
                };
                let media = Media {
                    audible: true,
                    playing: true,
                    title: Some(title.to_string()),
                    artist,
                    ..Media::default()
                };
                self.media_told(tab, media, cx);
            }
            "download" => {
                let number = |at: usize| words.get(at)?.parse::<u64>().ok();
                let (size, percent) = (number(2)? * 1024, number(3)?);
                self.rehearse_download(first, &rest(4), size, percent, cx);
            }
            "downloads" => self.downloads_open = true,
            "extension" => {
                let (icon, badge, name) = (words.get(1)?, words.get(2)?, rest(3));
                self.rehearse_extension(icon, badge, name, cx);
            }
            "extensions" => self.extensions.open(window.bounds()),
            "engine" => {
                let browser = self.browser.read(cx);
                let mut settings = browser.settings().clone();
                settings.set_search_engine(browser.search().with_bang(first)?);
                self.change_settings(settings, cx);
            }
            "logins" => {
                let file = CAMERA.with_borrow(|camera| camera.beside.join(first));
                let csv = zeroize::Zeroizing::new(std::fs::read_to_string(file).ok()?);
                let passwords = self.browser.read(cx).passwords().clone();
                // The store opens the first time it is asked, away from the
                // window.
                passwords.update(cx, |passwords, cx| passwords.wake(cx));
                cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(600))
                        .await;
                    let importing =
                        passwords.update(cx, |passwords, cx| passwords.import_local(csv, cx));
                    if let Err(error) = importing.await {
                        eprintln!("rehearsal: the logins are not kept: {error}");
                    }
                })
                .detach();
            }
            "nobar" => self.bar = None,
            "light" | "dark" => {
                let mut settings = self.browser.read(cx).settings().clone();
                settings.appearance = match words[0] {
                    "light" => Appearance::Light,
                    _ => Appearance::Dark,
                };
                self.change_settings(settings, cx);
            }
            "glass" => {
                let mut settings = self.browser.read(cx).settings().clone();
                settings.tint = Tint::ALL
                    .into_iter()
                    .find(|tint| tint.label().eq_ignore_ascii_case(first))?;
                settings.translucent = Some(true);
                self.change_settings(settings, cx);
            }
            "search" => {
                self.bar = Some(Listing::Places);
                self.command_bar
                    .update(cx, |bar, cx| bar.reset(Listing::Places, &rest(1), cx));
                self.offer_suggestions(cx);
            }
            "carried" => self.set_image_over(Some(ImageZone::Bar), cx),
            "image" => {
                let file = CAMERA.with_borrow(|camera| camera.beside.join(first));
                self.image_dropped(Given::File(file), true, window, cx);
            }
            _ => return None,
        }
        Some(())
    }
}
