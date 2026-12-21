//! Arrivals and removals that make room: what joins a list opens its space
//! while it fades in, and what leaves gives its space back while it fades
//! out, so that its neighbours slide and never jump. Items that come or go
//! together can open or close their room as one: see [`as_one`].

use super::{Follower, Timing};
use gpui::{App, ElementId, Window};
use std::time::Instant;

/// An item of a list as it is to be drawn this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Present<T> {
    pub item: T,
    /// From 0, not there, to 1, there: the share of its room the item takes,
    /// and how opaque it is.
    pub presence: f32,
    /// The item is no longer in the list and is on its way out. It is drawn
    /// as it last was, and takes no input.
    pub leaving: bool,
}

struct Entry<K, T> {
    key: K,
    item: T,
    presence: Follower,
    leaving: bool,
}

/// Who is in a list, arriving in it or leaving it.
struct Roster<K, T> {
    entries: Vec<Entry<K, T>>,
    /// Whether the list has been drawn before: what is in it the first time
    /// was already there and does not arrive.
    drawn: bool,
}

impl<K: PartialEq + Clone, T> Roster<K, T> {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            drawn: false,
        }
    }

    /// Takes in the list as it now is.
    fn take(&mut self, items: Vec<(K, T)>, timing: Timing, now: Instant) {
        let first = !std::mem::replace(&mut self.drawn, true);

        // Those no longer in the list, each with the key of who it came after.
        let mut gone: Vec<(Option<K>, Entry<K, T>)> = Vec::new();
        let mut staying: Vec<Entry<K, T>> = Vec::new();
        let mut previous = None;
        for entry in std::mem::take(&mut self.entries) {
            let key = entry.key.clone();
            if items.iter().any(|(item_key, _)| *item_key == entry.key) {
                staying.push(entry);
            } else {
                gone.push((previous, entry));
            }
            previous = Some(key);
        }

        self.entries = items
            .into_iter()
            .map(|(key, item)| {
                let known = staying.iter().position(|entry| entry.key == key);
                let mut entry = match known {
                    Some(index) => Entry {
                        item,
                        // Back before it had finished leaving.
                        leaving: false,
                        ..staying.swap_remove(index)
                    },
                    None => Entry {
                        key,
                        item,
                        presence: Follower::at(if first { 1. } else { 0. }),
                        leaving: false,
                    },
                };
                entry.presence.send_at(1., timing, now);
                entry
            })
            .collect();

        for (after, mut entry) in gone {
            entry.leaving = true;
            entry.presence.send_at(0., timing, now);
            if !entry.presence.is_moving_at(now) {
                continue;
            }
            // It stays where it was: after who it came after, or first.
            let index = after
                .and_then(|after| self.entries.iter().position(|entry| entry.key == after))
                .map_or(0, |index| index + 1);
            self.entries.insert(index, entry);
        }
    }

    fn is_moving(&self, now: Instant) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.presence.is_moving_at(now))
    }
}

impl<K, T: Clone> Roster<K, T> {
    fn present(&self, now: Instant) -> Vec<Present<T>> {
        self.entries
            .iter()
            .map(|entry| Present {
                item: entry.item.clone(),
                presence: entry.presence.value_at(now),
                leaving: entry.leaving,
            })
            .collect()
    }
}

/// The list named `key` as it is to be drawn: `items`, each under a key that
/// stays its own, with those that have just left kept in their place until
/// they are gone. Call it each time the view is drawn.
///
/// What is in the list the first time does not arrive: it was there. With
/// [`Timing::NONE`], items come and go at once.
pub fn presence<K, T>(
    key: impl Into<ElementId>,
    items: Vec<(K, T)>,
    timing: Timing,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Present<T>>
where
    K: PartialEq + Clone + 'static,
    T: Clone + 'static,
{
    let roster = window.use_keyed_state(key, cx, |_, _| Roster::new());
    let timing = timing.in_effect(cx);
    let (present, moving) = roster.update(cx, |roster, _| {
        let now = Instant::now();
        roster.take(items, timing, now);
        (roster.present(now), roster.is_moving(now))
    });
    if moving {
        window.request_animation_frame();
    }
    present
}

/// Has the items that came or are going together, side by side, open or
/// give back their room as one region, a wipe through them, rather than
/// each at once in its own room: what a folder holds as it opens, or a
/// list of rows that went in one change.
///
/// Items of one run arrive (or leave) at the same moment, so they share
/// one presence: a run of `n` takes `presence × n` rows of room, the first
/// of them whole and the one at the wipe's edge in part. An item that
/// arrives alone is drawn as it was.
pub fn as_one<T>(items: &mut [Present<T>]) {
    let mut start = 0;
    while start < items.len() {
        let first = &items[start];
        let (presence, leaving) = (first.presence, first.leaving);
        let mut end = start + 1;
        if presence < 1. {
            while end < items.len()
                && items[end].leaving == leaving
                && (items[end].presence - presence).abs() < 1e-4
            {
                end += 1;
            }
            let run = (end - start) as f32;
            for (index, item) in items[start..end].iter_mut().enumerate() {
                item.presence = (presence * run - index as f32).clamp(0., 1.);
            }
        }
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens;

    fn present(presence: f32, leaving: bool) -> Present<()> {
        Present {
            item: (),
            presence,
            leaving,
        }
    }

    fn shares(items: &[Present<()>]) -> Vec<f32> {
        items.iter().map(|item| item.presence).collect()
    }

    #[test]
    fn rows_that_come_together_are_uncovered_as_one() {
        // A folder of four rows opening, halfway: the first two are there,
        // the rows around them are not touched.
        let mut items = vec![
            present(1., false),
            present(0.5, false),
            present(0.5, false),
            present(0.5, false),
            present(0.5, false),
            present(1., false),
        ];
        as_one(&mut items);
        assert_eq!(shares(&items), [1., 1., 1., 0., 0., 1.]);
        // A quarter of the way, the second is in part.
        let mut items = vec![present(0.375, false), present(0.375, false)];
        as_one(&mut items);
        assert_eq!(shares(&items), [0.75, 0.]);
        // The room the run takes is the room it took.
        let mut items = vec![present(0.3, true); 3];
        as_one(&mut items);
        assert!((shares(&items).iter().sum::<f32>() - 0.9).abs() < 1e-4);
        assert_eq!(shares(&items)[2], 0.);
    }

    #[test]
    fn rows_that_come_and_rows_that_go_are_wiped_apart() {
        // Rows leaving next to rows arriving at the same share are two
        // runs, as are two runs at different shares.
        let mut items = vec![present(0.5, true), present(0.5, false), present(0.2, false)];
        as_one(&mut items);
        assert_eq!(shares(&items), [0.5, 0.5, 0.2]);
    }

    fn list(keys: &[u32]) -> Vec<(u32, u32)> {
        keys.iter().map(|key| (*key, *key)).collect()
    }

    /// What is drawn: each item, how present it is, and whether it is leaving.
    fn drawn(roster: &Roster<u32, u32>, now: Instant) -> Vec<(u32, f32, bool)> {
        roster
            .present(now)
            .into_iter()
            .map(|present| (present.item, present.presence, present.leaving))
            .collect()
    }

    #[test]
    fn what_is_there_the_first_time_does_not_arrive() {
        let mut roster = Roster::new();
        let now = Instant::now();
        roster.take(list(&[1, 2]), Timing::REVEAL, now);
        assert_eq!(drawn(&roster, now), [(1, 1., false), (2, 1., false)]);
        assert!(!roster.is_moving(now));
    }

    #[test]
    fn what_joins_later_opens_its_room() {
        let mut roster = Roster::new();
        let now = Instant::now();
        roster.take(list(&[1]), Timing::REVEAL, now);
        roster.take(list(&[1, 2]), Timing::REVEAL, now);
        assert_eq!(drawn(&roster, now), [(1, 1., false), (2, 0., false)]);
        assert!(roster.is_moving(now));

        let arrived = now + tokens::DURATION_REVEAL;
        roster.take(list(&[1, 2]), Timing::REVEAL, arrived);
        assert_eq!(drawn(&roster, arrived), [(1, 1., false), (2, 1., false)]);
        assert!(!roster.is_moving(arrived));
    }

    #[test]
    fn what_leaves_keeps_its_place_until_it_is_gone() {
        let mut roster = Roster::new();
        let now = Instant::now();
        roster.take(list(&[1, 2, 3]), Timing::REVEAL, now);
        roster.take(list(&[1, 3]), Timing::REVEAL, now);
        assert_eq!(
            drawn(&roster, now),
            [(1, 1., false), (2, 1., true), (3, 1., false)]
        );

        let midway = now + tokens::DURATION_REVEAL / 2;
        roster.take(list(&[1, 3]), Timing::REVEAL, midway);
        let leaving = drawn(&roster, midway)[1];
        assert!(leaving.1 > 0. && leaving.1 < 1. && leaving.2);

        let gone = now + tokens::DURATION_REVEAL;
        roster.take(list(&[1, 3]), Timing::REVEAL, gone);
        assert_eq!(drawn(&roster, gone), [(1, 1., false), (3, 1., false)]);
    }

    #[test]
    fn the_first_of_the_list_leaves_from_the_top() {
        let mut roster = Roster::new();
        let now = Instant::now();
        roster.take(list(&[1, 2]), Timing::REVEAL, now);
        roster.take(list(&[2]), Timing::REVEAL, now);
        assert_eq!(drawn(&roster, now), [(1, 1., true), (2, 1., false)]);
    }

    #[test]
    fn neighbours_that_leave_together_keep_their_order() {
        let mut roster = Roster::new();
        let now = Instant::now();
        roster.take(list(&[1, 2, 3, 4]), Timing::REVEAL, now);
        roster.take(list(&[1, 4]), Timing::REVEAL, now);
        let order: Vec<u32> = drawn(&roster, now).iter().map(|row| row.0).collect();
        assert_eq!(order, [1, 2, 3, 4]);
    }

    #[test]
    fn what_comes_back_before_it_is_gone_returns_from_where_it_got_to() {
        let mut roster = Roster::new();
        let now = Instant::now();
        roster.take(list(&[1, 2]), Timing::REVEAL, now);
        roster.take(list(&[1]), Timing::REVEAL, now);
        let midway = now + tokens::DURATION_REVEAL / 2;
        let before = roster.present(midway)[1].presence;
        roster.take(list(&[1, 2]), Timing::REVEAL, midway);
        assert_eq!(drawn(&roster, midway), [(1, 1., false), (2, before, false)]);
    }

    #[test]
    fn without_a_timing_items_come_and_go_at_once() {
        let mut roster = Roster::new();
        let now = Instant::now();
        roster.take(list(&[1]), Timing::NONE, now);
        roster.take(list(&[2]), Timing::NONE, now);
        assert_eq!(drawn(&roster, now), [(2, 1., false)]);
        assert!(!roster.is_moving(now));
    }

    #[test]
    fn an_item_that_changes_is_drawn_as_it_now_is() {
        let mut roster = Roster::new();
        let now = Instant::now();
        roster.take(vec![(1, 10)], Timing::REVEAL, now);
        roster.take(vec![(1, 11)], Timing::REVEAL, now);
        assert_eq!(roster.present(now)[0].item, 11);
    }
}
