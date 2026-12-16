//! Where each page's window should be, worked out from what the application
//! asked for.

use crate::{Overlay, PageId, Rect};

/// How a page's window is placed in the host window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placement {
    Hidden,
    Shown {
        area: Rect,
        /// The parts cut out of the window, relative to `area`.
        cutouts: Vec<Overlay>,
        /// The mouse goes through to the host window.
        inert: bool,
    },
}

/// What the application asked for, all pages together.
#[derive(Clone, Debug, Default)]
pub struct Arrangement {
    pub shown: Option<PageId>,
    pub area: Option<Rect>,
    pub overlays: Vec<Overlay>,
    pub inert: bool,
}

impl Arrangement {
    /// Where `page` goes. A page is shown only once the application has said
    /// both which page is visible and where.
    pub fn placement_of(&self, page: PageId) -> Placement {
        match self.area {
            Some(area) if self.shown == Some(page) && area.width > 0 && area.height > 0 => {
                Placement::Shown {
                    area,
                    cutouts: self
                        .overlays
                        .iter()
                        .filter_map(|overlay| cutout(overlay, &area))
                        .collect(),
                    inert: self.inert,
                }
            }
            _ => Placement::Hidden,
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

    fn arrangement() -> Arrangement {
        Arrangement {
            shown: Some(PageId(1)),
            area: Some(AREA),
            ..Default::default()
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
}
