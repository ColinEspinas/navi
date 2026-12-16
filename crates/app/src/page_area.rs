//! The part of the window where the active tab's page is.
//!
//! A site's page is drawn by the engine, under the shell: this element
//! draws nothing where the page shows, tells the shell where that is, and
//! draws what goes over the page: its rounded corners, its loading line. A
//! built-in page is drawn here, by the shell, in the same place and shape.

use browser_core::TabId;
use fndn::{
    ActiveTheme as _, ProgressLine,
    motion::{self, Timing, faded},
    tokens,
};
use gpui::{
    AnyElement, App, Bounds, ElementId, Hsla, IntoElement, ParentElement as _, Pixels, RenderOnce,
    Styled as _, Window, canvas, div, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

const RADIUS: f32 = tokens::RADIUS_CARD;

/// The width of the column a built-in page sets a list or a form in. It is
/// the same on each of them: going from one to another moves nothing aside.
pub const COLUMN_WIDTH: f32 = 860.;

pub type AreaHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

pub enum Content {
    /// The page of the active tab.
    Page {
        tab: TabId,
        /// The engine has not made the page yet: the area is filled meanwhile.
        pending: bool,
        /// How far the page has loaded, while it loads.
        progress: Option<f32>,
    },
    /// A built-in page, as the shell drew it.
    BuiltIn(AnyElement),
}

#[derive(IntoElement)]
pub struct PageArea {
    content: Content,
    on_area: AreaHandler,
}

impl PageArea {
    /// `on_area` is told where the engine's page goes each time one is shown.
    pub fn new(content: Content, on_area: AreaHandler) -> Self {
        Self { content, on_area }
    }
}

impl RenderOnce for PageArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let area = div().relative().flex_1().min_w_0().h_full();
        match self.content {
            Content::Page {
                tab,
                pending,
                progress,
            } => {
                let on_area = self.on_area;
                let key = |name: &'static str| ElementId::NamedInteger(name.into(), tab.as_u64());
                // The cover lifts off the page when the page is there.
                let cover = motion::follow(
                    key("page-cover"),
                    if pending { 1. } else { 0. },
                    Timing::BASE,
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
                .when(cover > 0., |area| {
                    area.child(div().absolute().inset_0().bg(faded(colors.page, cover)))
                })
                .children(Corner::ALL.map(|corner| corner.cover(colors.canvas.into())))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(RADIUS))
                        .right(px(RADIUS))
                        .child(ProgressLine::new(key("page-progress"), progress)),
                )
            }
            // A surface joined to the shell around it, in the page's shape.
            Content::BuiltIn(page) => area.bg(colors.canvas).child(
                div()
                    .size_full()
                    .rounded(px(RADIUS))
                    .bg(colors.surface)
                    .overflow_hidden()
                    .child(page),
            ),
        }
    }
}

/// A corner of the page. The engine draws pages square; each corner is
/// rounded by drawing over it the part of the surroundings that a rounded
/// page would let through.
#[derive(Clone, Copy)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    fn cover(self, color: Hsla) -> impl IntoElement {
        // A ring whose hole has the page's rounded corner, seen through a
        // window the size of that corner: what shows is what lies outside it.
        let ring = div()
            .absolute()
            .size(px(RADIUS * 4.))
            .rounded(px(RADIUS * 2.))
            .border(px(RADIUS))
            .border_color(color);
        let window = div().absolute().size(px(RADIUS)).overflow_hidden();
        let (window, ring) = match self {
            Corner::TopLeft | Corner::TopRight => (window.top_0(), ring.top(px(-RADIUS))),
            Corner::BottomLeft | Corner::BottomRight => {
                (window.bottom_0(), ring.bottom(px(-RADIUS)))
            }
        };
        let (window, ring) = match self {
            Corner::TopLeft | Corner::BottomLeft => (window.left_0(), ring.left(px(-RADIUS))),
            Corner::TopRight | Corner::BottomRight => (window.right_0(), ring.right(px(-RADIUS))),
        };
        window.child(ring)
    }
}
