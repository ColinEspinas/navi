//! The browser's side of the login forms of pages: what their frames tell,
//! placed in the page and told to the application, and the filling of one
//! the user chose a login for. See [`crate::logins`] for the channel.
//!
//! Every frame names itself only by being the one a message came from: its
//! origin is read from the address the browser committed for it.

use crate::{
    Credentials, FrameId, LoginField, LoginFrame, NewPasswordAsks, PageEvent, PageId, Rect,
    backend::{browser_of, send_page},
    logins::{self, Kind, Outcome, Place, Report, Role},
};
use cef::*;
use std::{cell::RefCell, collections::HashMap, time::Instant};

/// What is known of the frames of a page the user went into.
#[derive(Default)]
struct Frames {
    /// Where the frame the user last went into starts in each frame that
    /// holds it, by the holder's name: how a field of a frame is placed in
    /// the page.
    entered: HashMap<String, Place>,
    /// Fields entered in a frame whose place in the page is not known yet,
    /// and what is told of each once it is: its holder tells it a moment
    /// later.
    waiting: Vec<(Frame, Place, Placed)>,
}

/// What is told of a field once its place in the page is known.
type Placed = Box<dyn FnOnce(Rect)>;

/// The most fields kept waiting for their frame's place.
const MOST_WAITING: usize = 4;

thread_local! {
    static FRAMES: RefCell<HashMap<PageId, Frames>> = RefCell::new(HashMap::new());
    /// What the user sent in each page, until it is known to be taken. It
    /// goes from a document to the next, and only with the page.
    static OUTCOMES: RefCell<HashMap<PageId, Outcome<LoginFrame>>> =
        RefCell::new(HashMap::new());
}

fn text(text: CefStringUserfree) -> String {
    CefString::from(&text).to_string()
}

/// A message came from a frame of `page`. `true` when it was one of those
/// about logins.
pub fn heard(
    page: PageId,
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    message: &ProcessMessage,
) -> bool {
    if text(message.name()) != logins::REPORT {
        return false;
    }
    let (Some(browser), Some(frame), Some(arguments)) = (browser, frame, message.argument_list())
    else {
        return true;
    };
    // The origin is the browser's word for the frame, not the page's.
    let Some(origin) = logins::origin_of(&text(frame.url())) else {
        return true;
    };
    let kind = text(arguments.string(0));
    let what = text(arguments.string(1));
    let Some(report) = logins::read(&kind, &what) else {
        log::debug!("{page:?} told something of its logins that is not read: {kind}");
        return true;
    };
    log::debug!("a frame of {page:?} at {origin} told: {kind}");
    let at = LoginFrame {
        frame: FrameId(text(frame.identifier())),
        origin,
    };
    match report {
        Report::Focus { role, place } => {
            let field = match role {
                Role::Username => LoginField::Username,
                Role::Password => LoginField::Password,
                Role::Code => LoginField::OneTimeCode,
            };
            let placed = move |bounds| {
                send_page(page, PageEvent::LoginFieldEntered { at, field, bounds });
            };
            place_in_page(page, browser, frame.clone(), place, Box::new(placed));
        }
        Report::Fresh { asks, place } => {
            let length = |said: i64| usize::try_from(said).ok().filter(|said| *said > 0);
            let asks = NewPasswordAsks {
                username: asks.username,
                rules: asks.rules,
                pattern: asks.pattern,
                min_length: length(asks.min),
                max_length: length(asks.max),
            };
            let placed = move |bounds| {
                send_page(
                    page,
                    PageEvent::NewPasswordFieldEntered { at, asks, bounds },
                );
            };
            place_in_page(page, browser, frame.clone(), place, Box::new(placed));
        }
        Report::Strong {
            username,
            password,
            place,
        } => {
            let login = Credentials {
                name: username,
                password,
            };
            let placed = move |bounds| {
                send_page(page, PageEvent::StrongPasswordHeld { at, login, bounds });
            };
            place_in_page(page, browser, frame.clone(), place, Box::new(placed));
        }
        Report::Name(name) => send_page(page, PageEvent::UsernameGiven { at, name }),
        Report::Frame(place) => {
            let identifier = at.frame.0;
            let waiting = FRAMES.with_borrow_mut(|frames| {
                let frames = frames.entry(page).or_default();
                frames.entered.insert(identifier, place);
                std::mem::take(&mut frames.waiting)
            });
            for (frame, place, placed) in waiting {
                place_in_page(page, browser, frame, place, placed);
            }
        }
        Report::Leave => send_page(page, PageEvent::LoginFieldLeft),
        Report::Submit(sent) => OUTCOMES.with_borrow_mut(|outcomes| {
            let outcome = outcomes.entry(page).or_insert_with(Outcome::new);
            outcome.sent(at, sent, Instant::now());
        }),
        Report::Settled { taken } => {
            let taken = OUTCOMES.with_borrow_mut(|outcomes| {
                let outcome = outcomes.get_mut(&page)?;
                // Another frame has no word in it.
                (outcome.from() == Some(&at)).then(|| outcome.settled(taken, Instant::now()))?
            });
            signed_in(page, taken);
        }
        Report::Forms(forms) => {
            let is_main = frame.is_main() != 0;
            let taken = OUTCOMES.with_borrow_mut(|outcomes| {
                let outcome = outcomes.get_mut(&page)?;
                let from = outcome.from()?;
                // The document that took the place of the one it was sent
                // from, or of the whole page around it: not another frame
                // that was loading meanwhile.
                if !is_main && from.frame != at.frame {
                    return None;
                }
                let same_origin = from.origin == at.origin;
                outcome.document(&forms, same_origin, Instant::now())
            });
            signed_in(page, taken);
        }
    }
    true
}

/// Tells the application what a site took, if it took it.
fn signed_in(page: PageId, taken: Option<(LoginFrame, logins::Sent)>) {
    let Some((at, sent)) = taken else {
        return;
    };
    log::debug!("{page:?} took what was sent at {}: {sent:?}", at.origin);
    let current = (sent.kind == Kind::Change && !sent.current.is_empty()).then(|| Credentials {
        name: sent.username.clone(),
        password: sent.current,
    });
    let login = Credentials {
        name: sent.username,
        password: sent.password,
    };
    send_page(page, PageEvent::SignedIn { at, login, current });
}

/// Has `placed` told where `place`, a place in `frame`, is in the page,
/// once that is known: at once for the page's own document, or a frame
/// whose holders told where it starts; once they did for another.
///
/// The holders tell it as the user goes into a frame, through the script of
/// the login forms, which runs in every document.
pub(crate) fn place_in_page(
    page: PageId,
    browser: &Browser,
    frame: Frame,
    place: Place,
    placed: Placed,
) {
    let mut x = place.x;
    let mut y = place.y;
    let mut inner = frame.clone();
    while let Some(holder) = inner.parent() {
        let known = FRAMES.with_borrow(|frames| {
            frames
                .get(&page)
                .and_then(|frames| frames.entered.get(&text(holder.identifier())).copied())
        });
        let Some(start) = known else {
            FRAMES.with_borrow_mut(|frames| {
                let waiting = &mut frames.entry(page).or_default().waiting;
                if waiting.len() >= MOST_WAITING {
                    drop(waiting.remove(0));
                }
                waiting.push((frame.clone(), place, placed));
            });
            return;
        };
        x += start.x;
        y += start.y;
        inner = holder;
    }
    // A page's own pixels are the screen's once zoomed: a level is a power
    // of 1.2.
    let zoom = browser
        .host()
        .map_or(1., |host| 1.2f64.powf(host.zoom_level()));
    let units = |value: f64| (value * zoom).round() as i32;
    let bounds = Rect {
        x: units(x),
        y: units(y),
        width: units(place.width),
        height: units(place.height),
    };
    placed(bounds);
}

/// Has the frame `at` names fill its login with `login`, if its document
/// is still of `at`'s origin.
pub fn fill(page: PageId, at: &LoginFrame, login: Credentials) {
    send_fill(page, at, &login.name, &login.password, "");
}

/// Has the frame `at` names write `code` in its field of one-time codes, if
/// its document is still of `at`'s origin.
pub fn fill_code(page: PageId, at: &LoginFrame, code: String) {
    send_fill(page, at, "", &code, "code");
}

/// Has the frame `at` names write `password` in the field for a new one the
/// user was in, and where it is asked for again, if its document is still of
/// `at`'s origin.
pub fn fill_strong(page: PageId, at: &LoginFrame, password: String) {
    send_fill(page, at, "", &password, "strong");
}

fn send_fill(page: PageId, at: &LoginFrame, name: &str, password: &str, kind: &str) {
    let Some(frame) = browser_of(page).and_then(|browser| {
        browser.frame_by_identifier(Some(&CefString::from(at.frame.0.as_str())))
    }) else {
        log::debug!("{page:?} no longer has the frame its login was chosen for");
        return;
    };
    if frame.is_valid() == 0 || logins::origin_of(&text(frame.url())).as_ref() != Some(&at.origin) {
        log::info!("a login was not filled: its frame went to another origin");
        return;
    }
    let Some(mut message) = process_message_create(Some(&CefString::from(logins::FILL))) else {
        return;
    };
    if let Some(list) = message.argument_list() {
        list.set_string(0, Some(&CefString::from(name)));
        list.set_string(1, Some(&CefString::from(password)));
        list.set_string(2, Some(&CefString::from(at.origin.as_str())));
        list.set_string(3, Some(&CefString::from(kind)));
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
}

/// A page took another document, or closed: what its frames told is over.
pub fn forget(page: PageId) {
    FRAMES.with_borrow_mut(|frames| frames.remove(&page));
}

/// A page closed: what the user sent in it is not known to be taken, and
/// never will be.
pub fn closed(page: PageId) {
    forget(page);
    OUTCOMES.with_borrow_mut(|outcomes| outcomes.remove(&page));
}
