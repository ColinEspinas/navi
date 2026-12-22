//! The part of the window where the active tab's page is.
//!
//! A site's page is drawn by the engine, under the shell: this element
//! draws nothing where the page shows, tells the shell where that is, and
//! draws what goes over the page: its rounded corners, its edge, its
//! loading line. A
//! built-in page is drawn here, by the shell, in the same place and shape,
//! and so is what the shell says in place of a page that has nothing to
//! show.

use crate::find_bar;
use crate::link_status::LinkStatus;
use browser_core::TabId;
use fndn::{
    ActiveTheme as _, ProgressLine, Toast,
    motion::{self, Timing, faded},
    tokens, tooltip_chip,
};
use gpui::SharedString;
use gpui::{
    AnyElement, App, Bounds, Div, ElementId, FocusHandle, Hsla, InteractiveElement as _,
    IntoElement, NativeView, ParentElement as _, Pixels, RenderOnce, Rgba, Styled as _, Window,
    canvas, div, prelude::FluentBuilder as _, px, relative,
};
use std::rc::Rc;

pub(crate) const RADIUS: f32 = tokens::RADIUS_CARD;

/// How wide the line around the page is.
const EDGE: f32 = 1.;

/// How far from the page's top what floats over its corner stands: as far
/// as the page is from the shell around it.
const CORNER_TOP: f32 = tokens::SPACE_2;
/// And how far from the page's side: the same, past the room a page's own
/// scroll bar takes there.
const CORNER_SIDE: f32 = tokens::SPACE_2 + 16.;
/// How far from the side the page starts at what floats there stands:
/// no scroll bar is in the way.
const CORNER_START: f32 = tokens::SPACE_2;
/// The room what floats over the page's corner takes down from its top,
/// with what separates it from a notice under it.
const FLOATING_ROOM: f32 = find_bar::HEIGHT + tokens::SPACE_2;
/// The widest what the shell says in a page's place is set: a few words to
/// a line.
const MESSAGE_WIDTH: f32 = 480.;
/// How far down the area it starts, as a share of the area's height: near
/// the top, where a page starts, and not in the middle of nothing.
const MESSAGE_FROM_TOP: f32 = 0.12;

pub type AreaHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

pub enum Content {
    /// The page of the active tab.
    Page {
        tab: TabId,
        /// The page's view, where the shell is the one to put it in the
        /// window: it is drawn first, under everything else of the area.
        /// Without one the engine shows the page there by itself.
        view: Option<NativeView>,
        /// The page leaves the mouse to the shell.
        inert: bool,
        /// The engine has not made the page yet: the area is filled meanwhile.
        pending: bool,
        /// How far the page has loaded, while it loads.
        progress: Option<f32>,
        /// What the shell has just done about the page, to tell over it.
        notice: Option<Notice>,
        /// Something of the shell's that floats over the page's corner, such
        /// as the find bar.
        floating: Option<Floating>,
        /// What the page asks the user, over its other top corner: where
        /// pages start, and where the address says who they are.
        asking: Option<Floating>,
        /// What the page waits on the user for, in that same corner: who
        /// they are, or the answer to its dialog. It is answered before
        /// anything else the page asks.
        waited: Option<Floating>,
    },
    /// A built-in page, as the shell drew it: its cards stand on the
    /// darker ground, as fndn's settings do.
    BuiltIn(AnyElement),
    /// The new tab page, as the shell drew it. It has no cards, and a
    /// site's page comes in its place: it is on the surface, as what is
    /// said in place of a page is.
    NewTab(AnyElement),
    /// The active tab's page has nothing to show: what the shell says of it
    /// stands in its place, on the surface the new tab page is drawn on, so
    /// that it reads as the browser speaking and not as a page of the site.
    Message {
        tab: TabId,
        /// What is said, as the shell drew it. The area sets it in place.
        message: AnyElement,
        /// What the shell has just done about the page, to tell over it.
        notice: Option<Notice>,
    },
}

/// Something of the shell's over the page's corner.
pub struct Floating {
    pub element: AnyElement,
    /// From 0, not there, to 1, there: it fades and rises into place.
    pub shown: f32,
}

impl Floating {
    /// How far above its place it is drawn while it comes or goes.
    fn rise(&self, cx: &App) -> f32 {
        if cx.theme().reduced_motion() {
            0.
        } else {
            tokens::MOTION_ENTER_SHIFT * (1. - self.shown)
        }
    }
}

/// A word about what just happened to a page, such as its new zoom, told
/// over its corner for a moment.
#[derive(Clone)]
pub struct Notice {
    pub text: SharedString,
    /// The keys that do what the notice tells of, shown as a key hint.
    pub keys: Option<SharedString>,
    /// It is on show, or on its way out.
    pub showing: bool,
    /// What can be done about it: the notice is then a toast, with a
    /// button for it and one that closes it.
    pub action: Option<NoticeAction>,
}

/// What a notice runs when one of its buttons is pressed.
pub type NoticeHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The one thing a notice offers to do.
#[derive(Clone)]
pub struct NoticeAction {
    pub label: SharedString,
    /// Runs what the button does, and puts the notice away.
    pub run: NoticeHandler,
    /// Puts the notice away.
    pub close: NoticeHandler,
    /// Told where the toast is each time it is drawn: the page under it
    /// leaves the pointer to it there.
    pub on_bounds: AreaHandler,
}

#[derive(IntoElement)]
pub struct PageArea {
    content: Content,
    /// The area is the whole window: it has no corners to round.
    whole: bool,
    /// The area is inside a card, whose bottom corners have this radius.
    card: Option<f32>,
    /// The area is on its way to another place and size: the page is not in
    /// it, and it is filled meanwhile.
    moving: bool,
    /// A notice over a built-in page.
    notice: Option<Notice>,
    /// The link under the pointer in the page, told in its corner.
    link: Option<LinkStatus>,
    /// What has the keys in a page the shell draws: Tab goes through its
    /// controls.
    keys: Option<FocusHandle>,
    on_area: AreaHandler,
}

impl PageArea {
    /// `on_area` is told where the engine's page goes each time one is shown.
    pub fn new(content: Content, on_area: AreaHandler) -> Self {
        Self {
            content,
            whole: false,
            card: None,
            moving: false,
            notice: None,
            link: None,
            keys: None,
            on_area,
        }
    }

    /// The area is the inside of a card the shell draws, under the card's
    /// header: the corners are the card's, of which the two at the bottom
    /// are rounded by `radius`. What is drawn here follows them, and
    /// nothing rounds the page's own: the engine cuts its window to them.
    pub fn within(mut self, radius: f32) -> Self {
        self.card = Some(radius);
        self
    }

    /// The area fills the window, for a page that took the whole screen:
    /// its corners are the screen's.
    pub fn whole(mut self, whole: bool) -> Self {
        self.whole = whole;
        self
    }

    /// What the shell just did, told over a built-in page as it is over a
    /// site's.
    pub fn notice(mut self, notice: Option<Notice>) -> Self {
        self.notice = notice;
        self
    }

    /// The link under the pointer in the page, if there is one, or the
    /// last one while its pill fades.
    pub fn link(mut self, link: Option<LinkStatus>) -> Self {
        self.link = link;
        self
    }

    /// What has the keys in a page the shell draws, a built-in page or
    /// what it says in place of a page: Tab and Shift+Tab go through the
    /// controls inside it. The pane the keys are in has it.
    pub fn keys(mut self, keys: Option<FocusHandle>) -> Self {
        self.keys = keys;
        self
    }

    /// The area moves, as a split opens or closes: the engine cannot fade
    /// its page or move it smoothly, so the page is put in once the area is
    /// in its place, and the area is filled at once until then.
    pub fn moving(mut self, moving: bool) -> Self {
        self.moving = moving;
        self
    }
}

impl RenderOnce for PageArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let area = div().relative().flex_1().min_w_0().h_full();
        let keys = self.keys;
        let card = self.card;
        // What the shell draws itself stands on: see [`Content`].
        let ground = match &self.content {
            Content::BuiltIn(_) => colors.page,
            _ => colors.surface,
        };
        // A page has any colour, the window's own included: a line tells
        // where it ends. The whole window and a card have their own edge.
        let edged = !self.whole && card.is_none();
        let area = match self.content {
            Content::Page {
                tab,
                view,
                inert,
                pending,
                progress,
                notice,
                floating,
                asking,
                waited,
            } => {
                let on_area = self.on_area;
                let key = |name: &'static str| ElementId::NamedInteger(name.into(), tab.as_u64());
                // The page's corners are drawn over it, but for the whole
                // window and a card. Over a blurred background the engine
                // rounds the page itself, and the corners drawn over it are
                // as see-through as the canvas around them: what is drawn
                // over the page under them is rounded or kept out of them.
                let cornered = edged;
                let see_through = cornered && crate::material::blurred(cx);
                // The cover lifts off the page when the page is there. It is
                // there at once when the area moves: the page is not.
                let cover = motion::follow(
                    key("page-cover"),
                    if pending || self.moving { 1. } else { 0. },
                    Timing::BASE.unless(self.moving),
                    window,
                    cx,
                );
                area.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, cx| on_area(bounds, window, cx),
                    )
                    .absolute()
                    .size_full(),
                )
                .children(view.map(|view| div().absolute().size_full().child(view)))
                // A page's view takes the mouse wherever nothing in front of
                // it keeps it: while it is to leave the mouse alone, the
                // whole of it is kept from it.
                .when(inert, |area| {
                    area.child(div().absolute().size_full().occlude())
                })
                .when(cover > 0., |area| {
                    area.child(
                        div()
                            .absolute()
                            .inset_0()
                            .when_some(card, |cover, radius| cover.rounded_b(px(radius)))
                            .when(see_through, |cover| cover.rounded(px(RADIUS)))
                            .bg(faded(colors.page, cover)),
                    )
                })
                // The line runs from one edge of the page to the other. It is
                // drawn before the page's corners, which round its ends with
                // them; under see-through corners it stops where they start.
                .child(
                    div()
                        .absolute()
                        .top(px(if edged { EDGE } else { 0. }))
                        .left(px(if see_through { RADIUS } else { 0. }))
                        .right(px(if see_through { RADIUS } else { 0. }))
                        .child(ProgressLine::new(key("page-progress"), progress)),
                )
                .when(cornered, |area| {
                    let canvas = crate::material::canvas(cx);
                    area.children(Corner::ALL.map(|corner| corner.cover(RADIUS, canvas.into())))
                })
                // Drawn over the page and taking no pointer: the page keeps
                // the link it is over.
                .children(
                    self.link.and_then(|link| {
                        crate::link_status::pill(link, key("page-link"), window, cx)
                    }),
                )
                // A notice is told under what floats in the same corner.
                .children(notice.and_then(|notice| {
                    let under = if floating.is_some() {
                        FLOATING_ROOM
                    } else {
                        0.
                    };
                    told(notice, key("page-notice"), under, window, cx)
                }))
                // What floats comes down into its place from under the
                // shell's edge, and goes back the way it came. Reduced
                // motion keeps the fade and drops the travel.
                .children(floating.map(|floating| {
                    div()
                        .absolute()
                        .top(px(CORNER_TOP - floating.rise(cx)))
                        .right(px(CORNER_SIDE))
                        .opacity(floating.shown)
                        // The pointer over it is the shell's, not the page's.
                        .occlude()
                        .child(floating.element)
                }))
                .children([asking, waited].into_iter().flatten().map(|asking| {
                    div()
                        .absolute()
                        .top(px(CORNER_TOP - asking.rise(cx)))
                        .left(px(CORNER_START))
                        .opacity(asking.shown)
                        .occlude()
                        .child(asking.element)
                }))
            }
            Content::BuiltIn(page) | Content::NewTab(page) => {
                let notice = self.notice.and_then(|notice| {
                    told(
                        notice,
                        ElementId::Name("built-in-notice".into()),
                        0.,
                        window,
                        cx,
                    )
                });
                area.bg(crate::material::canvas(cx))
                    .when_some(keys, |area, keys| area.track_focus(&keys))
                    .child(sheet(page, ground))
                    .children(notice)
            }
            Content::Message {
                tab,
                message,
                notice,
            } => {
                let message = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .size_full()
                    .overflow_hidden()
                    .child(div().flex_none().h(relative(MESSAGE_FROM_TOP)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(MESSAGE_WIDTH))
                            .max_w_full()
                            .child(message),
                    );
                // The same notice as over the page: it goes on being told
                // when the page comes back under it.
                let key = ElementId::NamedInteger("page-notice".into(), tab.as_u64());
                let said = sheet(message.into_any_element(), ground);
                let area = match keys {
                    Some(keys) => area.track_focus(&keys),
                    None => area,
                };
                match card {
                    // The card is the surface: this is the foot of it.
                    Some(radius) => area.child(said.rounded_t(px(0.)).rounded_b(px(radius))),
                    None => area.bg(crate::material::canvas(cx)).child(said),
                }
                .children(notice.and_then(|notice| told(notice, key, 0., window, cx)))
            }
        };
        area.when(edged, |area| area.child(edge(colors.line)))
    }
}

/// The line along the inside of the page's edge, where the ring of a split's
/// focused pane is drawn over it. It is solid: on Windows the page is
/// another window under this one, and a line that let it through would
/// glare on a display in HDR. It takes no pointer.
fn edge(color: Rgba) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(RADIUS))
        .border(px(EDGE))
        .border_color(color)
}

/// What the shell draws in the page's place: a sheet joined to the shell
/// around it, in the page's shape, filled with `ground`. The fill is the
/// sheet's and never its content's: GPUI clips to rectangles, and a content
/// with a fill of its own would square the corners.
fn sheet(content: AnyElement, ground: Rgba) -> Div {
    div()
        .size_full()
        .rounded(px(RADIUS))
        .bg(ground)
        .overflow_hidden()
        .child(content)
}

/// A notice over the area's corner, `under` what floats there by that much.
/// Nothing once it has left.
fn told(
    notice: Notice,
    key: ElementId,
    under: f32,
    window: &mut Window,
    cx: &mut App,
) -> Option<Div> {
    // It comes as a tooltip does, and leaves faster; a toast comes as fndn's
    // toasts do, rising into its place.
    let timing = match (&notice.action, notice.showing) {
        (Some(_), showing) => Toast::timing(showing),
        (None, true) => Timing::TOOLTIP,
        (None, false) => Timing::FAST_OUT,
    };
    let shown = motion::follow_from(
        key,
        0.,
        if notice.showing { 1. } else { 0. },
        timing,
        window,
        cx,
    );
    (shown > 0.).then(|| match notice.action {
        Some(action) => {
            let (run, close) = (action.run, action.close);
            div()
                .absolute()
                .top(px(CORNER_TOP + under - Toast::arrival(shown, cx)))
                .right(px(CORNER_SIDE))
                .opacity(shown)
                .child({
                    let on_bounds = action.on_bounds;
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                    )
                    .absolute()
                    .size_full()
                })
                .child(
                    Toast::new("notice-toast", notice.text)
                        .action(action.label, move |_, window, cx| run(window, cx))
                        .on_close(move |_, window, cx| close(window, cx)),
                )
        }
        None => div()
            .absolute()
            .top(px(CORNER_TOP + under))
            .right(px(CORNER_SIDE))
            .opacity(shown)
            .child(tooltip_chip(notice.text, notice.keys, cx)),
    })
}

/// A corner of the page. The engine draws pages square; each corner is
/// rounded by drawing over it the part of the surroundings that a rounded
/// page would let through. So is a corner of what the shell has over a
/// page, where the surroundings are to be seen around it.
#[derive(Clone, Copy)]
pub(crate) enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub(crate) const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    /// What lies outside this corner, rounded by `radius`, of the element
    /// this is a child of, filled with `color`.
    pub(crate) fn cover(self, radius: f32, color: Hsla) -> impl IntoElement {
        // A ring whose hole has the page's rounded corner, seen through a
        // window the size of that corner: what shows is what lies outside it.
        let ring = div()
            .absolute()
            .size(px(radius * 4.))
            .rounded(px(radius * 2.))
            .border(px(radius))
            .border_color(color);
        let window = div().absolute().size(px(radius)).overflow_hidden();
        let (window, ring) = match self {
            Corner::TopLeft | Corner::TopRight => (window.top_0(), ring.top(px(-radius))),
            Corner::BottomLeft | Corner::BottomRight => {
                (window.bottom_0(), ring.bottom(px(-radius)))
            }
        };
        let (window, ring) = match self {
            Corner::TopLeft | Corner::BottomLeft => (window.left_0(), ring.left(px(-radius))),
            Corner::TopRight | Corner::BottomRight => (window.right_0(), ring.right(px(-radius))),
        };
        window.child(ring)
    }
}
