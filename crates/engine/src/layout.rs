//! Where each page's window should be, worked out from what the application
//! asked for.
//!
//! Two pages can be in view at once in each window of the application: the
//! visible one, which fills the page area, and one shown above it, in an
//! area of its own. Every other page is hidden.

use crate::{Corners, Overlay, PageId, Rect};

/// How a page's window is placed in the host window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placement {
    Hidden,
    Shown {
        area: Rect,
        /// How far the corners of the window are rounded.
        corners: Corners,
        /// The parts cut out of the window, relative to `area`.
        cutouts: Vec<Overlay>,
        /// The mouse goes through to the host window.
        inert: bool,
        /// Which of the two pages in view this is.
        level: Level,
    },
}

impl Placement {
    /// Whether this is the place of the page shown above the visible one.
    pub fn is_above(&self) -> bool {
        matches!(
            self,
            Placement::Shown {
                level: Level::Above,
                ..
            }
        )
    }
}

/// Which of the two pages in view a window is: their windows are stacked in
/// that order wherever they overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// The visible page, under the other one when there is one.
    Beneath,
    /// The page shown above the visible one.
    Above,
}

/// What the application asked for the pages of one of its windows, all of
/// them together.
#[derive(Clone, Debug, Default)]
pub struct Arrangement {
    pub shown: Option<PageId>,
    pub area: Option<Rect>,
    pub overlays: Vec<Overlay>,
    pub inert: bool,
    /// The page shown above the visible one.
    pub above: Option<PageId>,
    /// Where that page goes, and how far its corners are rounded.
    pub above_area: Option<(Rect, Corners)>,
}

impl Arrangement {
    /// Where `page` goes. A page is shown only once the application has said
    /// both which page it is, the visible one or the one above it, and
    /// where that one goes.
    pub fn placement_of(&self, page: PageId) -> Placement {
        let (area, corners, level) = if self.above == Some(page) {
            match self.above_area {
                Some((area, corners)) => (area, corners, Level::Above),
                None => return Placement::Hidden,
            }
        } else if self.shown == Some(page) {
            match self.area {
                Some(area) => (area, Corners::default(), Level::Beneath),
                None => return Placement::Hidden,
            }
        } else {
            return Placement::Hidden;
        };
        if area.width <= 0 || area.height <= 0 {
            return Placement::Hidden;
        }
        Placement::Shown {
            area,
            corners,
            cutouts: self
                .overlays
                .iter()
                .filter_map(|overlay| cutout(overlay, &area))
                .collect(),
            // The page under another is looked at, not used: a press on it
            // is the application's to hear, also before the page above has
            // been given its place.
            inert: self.inert || (level == Level::Beneath && self.above.is_some()),
            level,
        }
    }
}

/// The part of an overlay that is over the page, relative to the page.
/// `None` when the overlay does not touch it.
fn cutout(overlay: &Overlay, area: &Rect) -> Option<Overlay> {
    let rect = Rect {
        x: overlay.rect.x - area.x,
        y: overlay.rect.y - area.y,
        ..overlay.rect
    };
    let touches = rect.x < area.width
        && rect.y < area.height
        && rect.x + rect.width > 0
        && rect.y + rect.height > 0;
    touches.then_some(Overlay {
        rect,
        radius: overlay.radius,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 300,
        y: 40,
        width: 900,
        height: 700,
    };

    /// Where a page shown above the one in `AREA` goes.
    const CARD: Rect = Rect {
        x: 400,
        y: 100,
        width: 700,
        height: 600,
    };

    const ROUNDED: Corners = Corners {
        top_left: 0,
        top_right: 0,
        bottom_right: 14,
        bottom_left: 14,
    };

    fn arrangement() -> Arrangement {
        Arrangement {
            shown: Some(PageId(1)),
            area: Some(AREA),
            ..Default::default()
        }
    }

    /// Page 1 in view with page 2 above it.
    fn stacked() -> Arrangement {
        Arrangement {
            above: Some(PageId(2)),
            above_area: Some((CARD, ROUNDED)),
            ..arrangement()
        }
    }

    #[test]
    fn only_the_shown_page_is_visible() {
        let arrangement = arrangement();
        assert!(matches!(
            arrangement.placement_of(PageId(1)),
            Placement::Shown {
                area: AREA,
                inert: false,
                level: Level::Beneath,
                ..
            }
        ));
        assert_eq!(arrangement.placement_of(PageId(2)), Placement::Hidden);
    }

    #[test]
    fn a_page_stays_hidden_until_its_area_is_known() {
        let arrangement = Arrangement {
            shown: Some(PageId(1)),
            ..Default::default()
        };
        assert_eq!(arrangement.placement_of(PageId(1)), Placement::Hidden);
    }

    #[test]
    fn a_page_with_no_room_is_hidden() {
        let mut arrangement = arrangement();
        arrangement.area = Some(Rect { width: 0, ..AREA });
        assert_eq!(arrangement.placement_of(PageId(1)), Placement::Hidden);
    }

    #[test]
    fn an_overlay_is_cut_out_where_it_is_over_the_page() {
        let mut arrangement = arrangement();
        arrangement.overlays = vec![Overlay {
            rect: Rect {
                x: 400,
                y: 100,
                width: 560,
                height: 90,
            },
            radius: 14,
        }];
        let Placement::Shown { cutouts, .. } = arrangement.placement_of(PageId(1)) else {
            panic!("the page is shown");
        };
        assert_eq!(
            cutouts,
            [Overlay {
                rect: Rect {
                    x: 100,
                    y: 60,
                    width: 560,
                    height: 90
                },
                radius: 14
            }]
        );
    }

    #[test]
    fn an_overlay_beside_the_page_cuts_nothing() {
        let mut arrangement = arrangement();
        arrangement.overlays = vec![Overlay {
            rect: Rect {
                x: 0,
                y: 0,
                width: 280,
                height: 700,
            },
            radius: 0,
        }];
        assert!(matches!(
            arrangement.placement_of(PageId(1)),
            Placement::Shown { cutouts, .. } if cutouts.is_empty()
        ));
    }

    #[test]
    fn inert_pages_say_so() {
        let mut arrangement = arrangement();
        arrangement.inert = true;
        assert!(matches!(
            arrangement.placement_of(PageId(1)),
            Placement::Shown { inert: true, .. }
        ));
    }

    #[test]
    fn a_page_shown_above_has_its_own_area_and_the_one_beneath_keeps_its_own() {
        let arrangement = stacked();
        assert_eq!(
            arrangement.placement_of(PageId(2)),
            Placement::Shown {
                area: CARD,
                corners: ROUNDED,
                cutouts: Vec::new(),
                inert: false,
                level: Level::Above,
            }
        );
        assert!(arrangement.placement_of(PageId(2)).is_above());
        assert!(matches!(
            arrangement.placement_of(PageId(1)),
            Placement::Shown {
                area: AREA,
                corners: Corners {
                    top_left: 0,
                    top_right: 0,
                    bottom_right: 0,
                    bottom_left: 0
                },
                level: Level::Beneath,
                ..
            }
        ));
        assert!(!arrangement.placement_of(PageId(1)).is_above());
        assert_eq!(arrangement.placement_of(PageId(3)), Placement::Hidden);
    }

    #[test]
    fn the_page_beneath_another_leaves_the_mouse_to_the_application() {
        let arrangement = stacked();
        assert!(matches!(
            arrangement.placement_of(PageId(1)),
            Placement::Shown { inert: true, .. }
        ));
        assert!(matches!(
            arrangement.placement_of(PageId(2)),
            Placement::Shown { inert: false, .. }
        ));
    }

    #[test]
    fn the_page_beneath_is_inert_before_the_one_above_has_its_place() {
        let mut arrangement = stacked();
        arrangement.above_area = None;
        assert_eq!(arrangement.placement_of(PageId(2)), Placement::Hidden);
        assert!(matches!(
            arrangement.placement_of(PageId(1)),
            Placement::Shown { inert: true, .. }
        ));
    }

    #[test]
    fn inert_pages_are_inert_at_both_levels() {
        let mut arrangement = stacked();
        arrangement.inert = true;
        for page in [PageId(1), PageId(2)] {
            assert!(matches!(
                arrangement.placement_of(page),
                Placement::Shown { inert: true, .. }
            ));
        }
    }

    #[test]
    fn a_page_can_be_shown_above_no_other() {
        let mut arrangement = stacked();
        arrangement.shown = None;
        assert!(arrangement.placement_of(PageId(2)).is_above());
        assert_eq!(arrangement.placement_of(PageId(1)), Placement::Hidden);
    }

    #[test]
    fn an_overlay_is_cut_out_of_each_page_it_is_over_from_that_page_s_corner() {
        let mut arrangement = stacked();
        // Over a corner of the page above, and so over the one beneath too.
        arrangement.overlays = vec![Overlay {
            rect: Rect {
                x: 760,
                y: 110,
                width: 320,
                height: 36,
            },
            radius: 10,
        }];
        let cutouts = |page| match arrangement.placement_of(page) {
            Placement::Shown { cutouts, .. } => cutouts,
            Placement::Hidden => panic!("the page is shown"),
        };
        assert_eq!(cutouts(PageId(2))[0].rect.x, 360);
        assert_eq!(cutouts(PageId(2))[0].rect.y, 10);
        assert_eq!(cutouts(PageId(1))[0].rect.x, 460);
        assert_eq!(cutouts(PageId(1))[0].rect.y, 70);
    }

    #[test]
    fn a_page_above_with_no_room_is_hidden() {
        let mut arrangement = stacked();
        arrangement.above_area = Some((Rect { height: 0, ..CARD }, ROUNDED));
        assert_eq!(arrangement.placement_of(PageId(2)), Placement::Hidden);
    }
}
