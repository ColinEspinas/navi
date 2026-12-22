//! glide list — a column of rows that share one highlight, which travels
//! from row to row instead of each row lighting up on its own.
//!
//! The highlight follows the pointer, or the row the caller names (a list
//! driven from the keyboard too: a command bar, a menu). It glides between
//! rows, under the arrow keys as well, because it shows where the highlight
//! went. Its first appearance lands on its row without travel and fades in;
//! a row already highlighted when the list is first drawn is simply shown.
//!
//! A list given a height to stay within ([`GlideList::max_height`]) scrolls,
//! and brings the row the caller names into view. A row that takes the
//! keys wears its focus ring inside its edge
//! ([`focus::inset_ring`](crate::focus::inset_ring)), as the sidebar's rows
//! do, for the rows touch; see [`focus`](crate::focus).
//!
//! A rule can stand between two rows ([`GlideList::rule`]): the highlight
//! passes behind it and never stands on it. It is fndn's separator, a line
//! with the same space on both sides, and it can take only a share of its
//! room ([`GlideList::rule_present`]) while the rows it rules off come or go.
//! A group label can stand before a row too ([`GlideList::label`]), after
//! its rule when it has one: fndn's group label, which names the rows after
//! it and is passed over by the highlight as a rule is.
//!
//! Lists that stand one after the other can share the highlight
//! ([`GlideList::joined`]): it glides from one to the next as well.
//!
//! Rows are all as tall as each other, which is what lets the list place the
//! highlight before it has been laid out. Once it has, the highlight stands
//! where the rows were laid out: each length is rounded to the screen's
//! pixels on its own, and at a scale such as 125% a row falls short of its
//! height by a fraction of a pixel, which adds up down a long list. A row can take only a share of its room
//! ([`GlideList::row_present`]): one arriving or leaving, as
//! [`motion::presence`](crate::motion::presence) reports it.

use crate::{
    ActiveTheme as _,
    motion::{Follower, Timing, faded},
    tokens,
};
use gpui::{
    AnyElement, App, Context, ElementId, FontWeight, Global, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, WeakEntity, Window, WindowId, div,
    prelude::FluentBuilder as _, px,
};
use std::{collections::HashMap, rc::Rc, time::Duration};

type PointHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct GlideList {
    id: ElementId,
    rows: Vec<Row>,
    row_height: Pixels,
    gap: Pixels,
    radius: Pixels,
    max_height: Option<Pixels>,
    follows: Follows,
    on_point: Option<PointHandler>,
    /// The lists it hands its highlight to and takes it from.
    joined: Option<&'static str>,
    /// The next row added has a rule before it, which takes this share of
    /// its room, or that of the row when it has none of its own.
    rule_due: Option<Option<f32>>,
    /// The next row added has this group label before it.
    label_due: Option<SharedString>,
    rule_bleed: Pixels,
}

struct Row {
    key: ElementId,
    element: AnyElement,
    presence: f32,
    /// A rule stands before the row, and takes this share of its room.
    rule: Option<f32>,
    /// A group label stands before the row, after its rule.
    label: Option<SharedString>,
    /// How far inside the row the highlight stands, from its top and from
    /// its bottom.
    inset: [Pixels; 2],
    /// The pointer makes nothing of the row.
    unpointed: bool,
}

/// What a rule takes between two rows: a line, and the space on each side
/// of it.
const RULE_LINE: f32 = 1.;
const RULE_SPACE: f32 = tokens::SPACE_1;

/// A group label: one line of the smallest type, 6 pixels above it and 4
/// below, as fndn's recipe has it.
const LABEL_LINE: f32 = 16.;
const LABEL_TOP: f32 = 6.;
const LABEL_BOTTOM: f32 = 4.;
const LABEL_SIDE: f32 = 8.;
const LABEL_HEIGHT: f32 = LABEL_TOP + LABEL_LINE + LABEL_BOTTOM;

enum Follows {
    Pointer,
    /// The row at this position, as the caller keeps it.
    Row(Option<usize>),
}

/// How long the highlight of a joined list waits once the pointer has left
/// it: the pointer crosses the room between two lists in less.
const HANDOVER: Duration = Duration::from_millis(80);

/// The list of each group of joined ones that last showed a highlight.
#[derive(Default)]
struct Joined(HashMap<(WindowId, &'static str), WeakEntity<Glide>>);

impl Global for Joined {}

/// What the list keeps from one frame to the next.
struct Glide {
    /// The row the pointer is on.
    pointed: Option<ElementId>,
    /// The row the highlight stands on, or is going to.
    on: Option<ElementId>,
    top: Follower,
    shown: Follower,
    /// How far inside a row's place it stands, from its top and from its
    /// bottom: it takes that of a row on the way to it.
    inset: [Follower; 2],
    /// The share of a row's height the highlight has: that of its row, which
    /// may be arriving or leaving.
    height: f32,
    drawn: bool,
    scroll: ScrollHandle,
    /// The named row last brought into view, so that it is done once and the
    /// user can scroll away from it.
    revealed: Option<usize>,
    /// Where each row was laid out, from the list's top, as last drawn.
    laid_out: Vec<f32>,
    /// Where the list's top is in the window, as last drawn.
    origin: f32,
    /// Its highlight is on its way to a row of a joined list, which draws it
    /// too: each list shows the part that is over it.
    passing: bool,
    /// The pointer left it, and may be on its way to a joined list.
    leaving: Option<Task<()>>,
}

impl GlideList {
    pub fn new(id: impl Into<ElementId>, row_height: Pixels) -> Self {
        Self {
            id: id.into(),
            rows: Vec::new(),
            row_height,
            gap: px(0.),
            radius: px(tokens::RADIUS_CHIP),
            max_height: None,
            follows: Follows::Pointer,
            on_point: None,
            joined: None,
            rule_due: None,
            label_due: None,
            rule_bleed: px(0.),
        }
    }

    /// Puts a rule before the next row added: the rows after it are another
    /// group. It is not a row: positions do not count it. It takes the share
    /// of its room that this row takes of its own.
    pub fn rule(mut self) -> Self {
        self.rule_due = Some(None);
        self
    }

    /// Puts a group label before the next row added, after its rule when it
    /// has one: it names the rows from there to the next rule. It is not a
    /// row: positions do not count it, and the highlight passes over it.
    pub fn label(mut self, text: impl Into<SharedString>) -> Self {
        self.label_due = Some(text.into());
        self
    }

    /// Puts a rule before the next row added, as [`Self::rule`] does, which
    /// takes `presence` of its room, from 0 to 1, whatever the row after it
    /// takes: the caller knows when the groups it stands between come and go.
    pub fn rule_present(mut self, presence: f32) -> Self {
        self.rule_due = Some(Some(presence.clamp(0., 1.)));
        self
    }

    /// The room a rule takes between two rows of a list whose rows are `gap`
    /// apart: the line, and the same space on each side of it. The gap is
    /// part of that space, not added to it.
    pub fn rule_room(gap: Pixels) -> Pixels {
        px(RULE_LINE + RULE_SPACE) + rule_space_before(gap)
    }

    /// How far a rule runs past the list's sides: the padding of the
    /// surface the list is in, which a rule crosses.
    pub fn rule_bleed(mut self, bleed: Pixels) -> Self {
        self.rule_bleed = bleed;
        self
    }

    /// Adds a row the pointer makes nothing of: the highlight does not come
    /// to it, and [`Self::on_point`] is not called for it.
    pub fn row_unpointed(mut self, key: impl Into<ElementId>, row: impl IntoElement) -> Self {
        self = self.row(key, row);
        if let Some(row) = self.rows.last_mut() {
            row.unpointed = true;
        }
        self
    }

    /// How far inside the last row added the highlight stands, from the
    /// row's top and from its bottom. The row takes the pointer from edge to
    /// edge all the same.
    pub fn highlight_within(mut self, inset: [Pixels; 2]) -> Self {
        if let Some(row) = self.rows.last_mut() {
            row.inset = inset;
        }
        self
    }

    /// The space between two rows.
    pub fn gap(mut self, gap: Pixels) -> Self {
        self.gap = gap;
        self
    }

    /// The highlight's corners: those of the rows.
    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    /// Adds a row, under a key that stays its own as rows come and go.
    pub fn row(self, key: impl Into<ElementId>, row: impl IntoElement) -> Self {
        self.row_present(key, row, 1.)
    }

    /// Adds a row that takes `presence` of its room, from 0 to 1, and is as
    /// opaque.
    pub fn row_present(
        mut self,
        key: impl Into<ElementId>,
        row: impl IntoElement,
        presence: f32,
    ) -> Self {
        let presence = presence.clamp(0., 1.);
        let rule = self.rule_due.take().map(|own| own.unwrap_or(presence));
        self.rows.push(Row {
            key: key.into(),
            element: row.into_any_element(),
            presence,
            rule,
            label: self.label_due.take(),
            inset: [px(0.); 2],
            unpointed: false,
        });
        self
    }

    /// The most room the list takes. With more rows than fit, it scrolls.
    pub fn max_height(mut self, height: Pixels) -> Self {
        self.max_height = Some(height);
        self
    }

    /// Makes the highlight stand on the row at this position, and no longer
    /// follow the pointer by itself: the caller moves it, from the keyboard
    /// and from [`Self::on_point`].
    pub fn highlighted(mut self, row: Option<usize>) -> Self {
        self.follows = Follows::Row(row);
        self
    }

    /// Joins the list to the others of the window under the same name: the
    /// highlight glides from one to the other as the pointer does, as it
    /// does from row to row. What clips each list ends where what clips the
    /// next starts, for the highlight to be whole on its way.
    pub fn joined(mut self, name: &'static str) -> Self {
        self.joined = Some(name);
        self
    }

    /// Called with a row's position when the pointer comes onto it.
    pub fn on_point(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_point = Some(Rc::new(handler));
        self
    }
}

/// The space between a rule and the row before it, in a list whose rows
/// are `gap` apart: what the gap after that row leaves to add.
fn rule_space_before(gap: Pixels) -> Pixels {
    (px(RULE_SPACE) - gap).max(px(0.))
}

impl RenderOnce for GlideList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = cx.theme().colors().hover;
        let line = cx.theme().colors().line;
        let glide = window.use_keyed_state(self.id.clone(), cx, |_, _| Glide {
            pointed: None,
            on: None,
            top: Follower::at(0.),
            shown: Follower::at(0.),
            inset: [Follower::at(0.), Follower::at(0.)],
            height: 1.,
            drawn: false,
            scroll: ScrollHandle::new(),
            revealed: None,
            laid_out: Vec::new(),
            origin: 0.,
            passing: false,
            leaving: None,
        });

        // Where each row starts: every row before it takes its share of a row
        // and of the gap after it.
        let pitch = self.row_height + self.gap;
        let mut top = px(0.);
        let tops: Vec<Pixels> = self
            .rows
            .iter()
            .map(|row| {
                if let Some(presence) = row.rule {
                    top += Self::rule_room(self.gap) * presence;
                }
                if row.label.is_some() {
                    top += px(LABEL_HEIGHT) * row.presence;
                }
                let own = top;
                top += pitch * row.presence;
                own
            })
            .collect();
        // Where the rows were laid out, once they were, for as many as there
        // are: see the module's notes.
        let tops: Vec<Pixels> = {
            let laid_out = &glide.read(cx).laid_out;
            if laid_out.len() == tops.len() {
                laid_out.iter().map(|top| px(*top)).collect()
            } else {
                tops
            }
        };

        let travel = Timing::MOVE.in_effect(cx);
        // The highlight of a joined list, when it is this one's to take:
        // where it is, and how much it shows.
        let points = matches!(self.follows, Follows::Pointer)
            .then(|| glide.read(cx).pointed.as_ref())
            .flatten()
            .and_then(|key| self.rows.iter().position(|row| row.key == *key));
        let appears = glide.read(cx).shown.target() == 0. || glide.read(cx).passing;
        let mut taken = None;
        if let (Some(name), Some(row)) = (self.joined, points) {
            let other = cx
                .default_global::<Joined>()
                .0
                .insert(
                    (window.window_handle().window_id(), name),
                    glide.downgrade(),
                )
                .and_then(|other| other.upgrade())
                .filter(|other| appears && *other != glide);
            if let Some(other) = other {
                let origin = glide.read(cx).origin;
                let to = origin + f32::from(tops[row]);
                taken = other.update(cx, |other, cx| {
                    let shown = other.shown.value();
                    if shown == 0. {
                        return None;
                    }
                    let from = other.origin + other.top.value() - origin;
                    let inset = [other.inset[0].value(), other.inset[1].value()];
                    other.top.send(to - other.origin, travel);
                    for (own, to) in other.inset.iter_mut().zip(self.rows[row].inset) {
                        own.send(f32::from(to), travel);
                    }
                    other.shown.send(1., Timing::BASE);
                    other.passing = true;
                    other.pointed = None;
                    other.leaving = None;
                    cx.notify();
                    Some((from, shown, inset))
                });
            }
        }
        let (layer_top, layer_height, inset, shown, moving) = glide.update(cx, |glide, _| {
            let target = match &self.follows {
                Follows::Pointer => glide
                    .pointed
                    .as_ref()
                    .and_then(|key| self.rows.iter().position(|row| row.key == *key)),
                Follows::Row(row) => row.filter(|row| *row < self.rows.len()),
            };
            // The row the caller names is brought into view when it changes.
            let named = match &self.follows {
                Follows::Row(row) => target.and(*row),
                Follows::Pointer => None,
            };
            if let (Some(limit), Some(row)) = (self.max_height, named)
                && glide.revealed != named
            {
                let (top, bottom) = (tops[row], tops[row] + self.row_height);
                let mut offset = glide.scroll.offset();
                if top < -offset.y {
                    offset.y = -top;
                } else if bottom > limit - offset.y {
                    offset.y = limit - bottom;
                }
                glide.scroll.set_offset(offset);
            }
            glide.revealed = named;
            let first = !std::mem::replace(&mut glide.drawn, true);
            match target {
                Some(row) => {
                    let key = &self.rows[row].key;
                    let top = f32::from(tops[row]);
                    let inset = self.rows[row].inset.map(f32::from);
                    glide.passing = false;
                    if let Some((from, shown, from_inset)) = taken {
                        // It comes from a joined list.
                        glide.top.jump(from);
                        glide.top.send(top, travel);
                        for (own, (from, to)) in glide
                            .inset
                            .iter_mut()
                            .zip(from_inset.into_iter().zip(inset))
                        {
                            own.jump(from);
                            own.send(to, travel);
                        }
                        glide.shown.jump(shown);
                    } else if glide.shown.target() == 0. {
                        // It appears: on its row, not from where it last was.
                        glide.top.jump(top);
                        for (own, to) in glide.inset.iter_mut().zip(inset) {
                            own.jump(to);
                        }
                    } else if glide.on.as_ref() == Some(key) {
                        // Its row moved under it: it moves with the row.
                        glide.top.shift(top - glide.top.target());
                        for (own, to) in glide.inset.iter_mut().zip(inset) {
                            own.shift(to - own.target());
                        }
                    } else {
                        glide.top.send(top, travel);
                        for (own, to) in glide.inset.iter_mut().zip(inset) {
                            own.send(to, travel);
                        }
                    }
                    glide.on = Some(key.clone());
                    // A row that is leaving takes its highlight with it.
                    glide.height = self.rows[row].presence;
                    if first {
                        glide.shown.jump(1.);
                    } else {
                        glide.shown.send(1., Timing::BASE);
                    }
                }
                // On its way to another list, it is there until it arrives.
                None if glide.passing && glide.top.is_moving() => glide.on = None,
                None if glide.passing => {
                    glide.passing = false;
                    glide.shown.jump(0.);
                }
                None => {
                    glide.on = None;
                    glide.shown.send(0., Timing::BASE);
                }
            }
            (
                glide.top.value(),
                glide.height,
                [px(glide.inset[0].value()), px(glide.inset[1].value())],
                glide.shown.value(),
                glide.top.is_moving()
                    || glide.inset.iter().any(Follower::is_moving)
                    || glide.shown.is_moving(),
            )
        });
        if moving {
            window.request_animation_frame();
        }

        let leave = glide.clone();
        let joins = self.joined.is_some();
        let scroll = glide.read(cx).scroll.clone();
        // What the list holds, in order: the highlight when it shows, then
        // each row, after its rule when it has one.
        let layer = shown > 0.;
        // How many of the list's children stand before each row: its rule
        // and its label.
        let leads: Vec<usize> = self
            .rows
            .iter()
            .map(|row| usize::from(row.rule.is_some()) + usize::from(row.label.is_some()))
            .collect();
        let ink_2 = cx.theme().colors().ink_2;
        let measure = glide.clone();
        div()
            .on_children_prepainted(move |bounds, window, cx| {
                let mut flow = bounds.iter().skip(usize::from(layer));
                // The first that takes room stands at the list's top.
                let Some(origin) = bounds.get(usize::from(layer)).map(|first| first.origin.y)
                else {
                    return;
                };
                let laid_out: Vec<f32> = leads
                    .iter()
                    .filter_map(|leads| {
                        for _ in 0..*leads {
                            flow.next();
                        }
                        flow.next().map(|slot| f32::from(slot.origin.y - origin))
                    })
                    .collect();
                measure.update(cx, |glide, _| {
                    glide.origin = f32::from(origin);
                    let moved = glide.laid_out.len() != laid_out.len()
                        || glide
                            .laid_out
                            .iter()
                            .zip(&laid_out)
                            .any(|(was, now)| (was - now).abs() > 0.01);
                    if moved {
                        glide.laid_out = laid_out;
                        window.refresh();
                    }
                });
            })
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .when_some(self.max_height, |list, height| {
                list.max_h(height).overflow_y_scroll().track_scroll(&scroll)
            })
            .on_hover(move |hovered, _, cx| {
                if *hovered {
                    return;
                }
                let left = |glide: &mut Glide, cx: &mut Context<Glide>| {
                    if glide.pointed.take().is_some() {
                        cx.notify();
                    }
                };
                leave.update(cx, |glide, cx| {
                    if !joins {
                        return left(glide, cx);
                    }
                    glide.leaving = Some(cx.spawn(async move |glide, cx| {
                        cx.background_executor().timer(HANDOVER).await;
                        let _ = glide.update(cx, left);
                    }));
                });
            })
            .when(shown > 0., |list| {
                list.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(layer_top) + inset[0] * layer_height)
                        .h((self.row_height - inset[0] - inset[1]) * layer_height)
                        .rounded(self.radius)
                        .bg(faded(color, shown)),
                )
            })
            .children(self.rows.into_iter().enumerate().flat_map(|(index, row)| {
                let glide = glide.clone();
                let on_point = self.on_point.clone();
                let key = row.key.clone();
                // Drawn after the highlight, so over it as it passes.
                let rule = row.rule.map(|presence| {
                    div()
                        .flex_none()
                        .h(px(RULE_LINE) * presence)
                        .mt(rule_space_before(self.gap) * presence)
                        .mb(px(RULE_SPACE) * presence)
                        .mx(-self.rule_bleed)
                        .bg(line)
                        .into_any_element()
                });
                let label = row.label.map(|text| {
                    div()
                        .flex_none()
                        .h(px(LABEL_HEIGHT) * row.presence)
                        .overflow_hidden()
                        .when(row.presence < 1., |label| label.opacity(row.presence))
                        .pt(px(LABEL_TOP))
                        .px(px(LABEL_SIDE))
                        .text_size(px(tokens::TEXT_2XS))
                        .line_height(px(LABEL_LINE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ink_2)
                        .truncate()
                        .child(text)
                        .into_any_element()
                });
                let slot = div()
                    .id(row.key)
                    .flex_none()
                    .h(pitch * row.presence)
                    .when(row.presence < 1., |slot| {
                        slot.overflow_hidden().opacity(row.presence)
                    })
                    .when(!row.unpointed, |slot| {
                        slot.on_hover(move |hovered, window, cx| {
                            if !*hovered {
                                return;
                            }
                            glide.update(cx, |glide, cx| {
                                glide.leaving = None;
                                if glide.pointed.as_ref() != Some(&key) {
                                    glide.pointed = Some(key.clone());
                                    cx.notify();
                                }
                            });
                            if let Some(on_point) = &on_point {
                                on_point(index, window, cx);
                            }
                        })
                    })
                    .child(row.element)
                    .into_any_element();
                rule.into_iter().chain(label).chain(std::iter::once(slot))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_keeps_the_same_space_on_each_side() {
        // Between rows that touch, a line with its space above and below.
        assert_eq!(
            GlideList::rule_room(px(0.)),
            px(RULE_LINE + 2. * RULE_SPACE)
        );
        // The gap after the row before it is part of the space above.
        assert_eq!(
            GlideList::rule_room(px(1.)),
            px(RULE_LINE + 2. * RULE_SPACE - 1.)
        );
        // A gap wider than that space is all of it: nothing is taken back.
        assert_eq!(
            GlideList::rule_room(px(RULE_SPACE + 2.)),
            px(RULE_LINE + RULE_SPACE)
        );
    }
}
