//! What plays in the tabs of a window: which tabs sound, which are muted,
//! which tab the media row at the foot of the sidebar is for, and which
//! video goes into picture in picture as its tab is left.
//!
//! [`Playing`] hears what the engine tells of each tab's page: what its
//! media elements do ([`Told`]), and, where the engine is told so, that the
//! page began to sound whatever plays it, which it does not say the end of.
//! A tab heard that way is looked in again until it is found silent: see
//! [`Playing::to_look_in`].
//!
//! Muting is the tab's, not its page's: a muted tab whose page closes, to
//! sleep, is muted again when it wakes. It is not kept with the session.

use crate::session::TabId;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

/// What a tab's page tells of its media elements.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// An element plays, unmuted and with some volume.
    pub audible: bool,
    /// An element plays, heard or not.
    pub playing: bool,
    /// An element was paused partway and can go on.
    pub paused: bool,
    /// A video plays, with a picture.
    pub video: bool,
    /// The page shows a video in picture in picture.
    pub picture: bool,
    /// What the page says plays, if it says.
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// The mark a tab carries in the lists of tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// Its page sounds.
    Playing,
    /// The user muted it, whether its page sounds or not: a muted tab says
    /// so for as long as it is.
    Muted,
}

#[derive(Debug, Default)]
struct TabMedia {
    told: Told,
    /// The engine heard the page begin to sound, and it was not found
    /// silent since.
    heard: bool,
    muted: bool,
    /// When something last began to play in it, counted: the row is for
    /// the latest. Zero when nothing played in its document.
    began: u64,
    /// Its video went into picture in picture as the tab was left, and
    /// comes back when the tab is gone back to.
    pictured: bool,
}

impl TabMedia {
    fn sounds(&self) -> bool {
        self.told.audible || self.heard
    }

    /// Whether something plays in it now, heard or not.
    fn plays(&self) -> bool {
        self.told.playing || self.sounds()
    }

    /// Whether there is something the row can show for it.
    fn has_media(&self) -> bool {
        self.told.playing || self.sounds() || (self.told.paused && self.began > 0)
    }
}

/// What plays in the tabs of a window.
#[derive(Debug, Default)]
pub struct Playing {
    tabs: HashMap<TabId, TabMedia>,
    /// How many times something began to play.
    began: u64,
}

impl Playing {
    fn begin(&mut self) -> u64 {
        self.began += 1;
        self.began
    }

    /// The page of `tab` told what its media elements do.
    pub fn told(&mut self, tab: TabId, told: Told) {
        let began = {
            let was = self.tabs.get(&tab);
            let played = was.is_some_and(|was| was.told.playing || was.sounds());
            (told.playing || told.audible) && !played
        };
        let next = began.then(|| self.begin());
        let entry = self.tabs.entry(tab).or_default();
        // A page with nothing that played since its document came has
        // nothing to go on with: what was paused belongs to that document.
        if told == Told::default() && !entry.heard {
            entry.began = 0;
        }
        if let Some(next) = next {
            entry.began = next;
        }
        entry.told = told;
    }

    /// The engine heard the page of `tab` begin to sound.
    pub fn heard(&mut self, tab: TabId) {
        let began = !self.tabs.get(&tab).is_some_and(TabMedia::sounds);
        let next = began.then(|| self.begin());
        let entry = self.tabs.entry(tab).or_default();
        entry.heard = true;
        if let Some(next) = next {
            entry.began = next;
        }
    }

    /// The page of `tab` was looked in for sound: `Some(false)` when it
    /// was found silent, `Some(true)` when something there plays, `None`
    /// when that could not be told. Only silence ends what the engine
    /// heard: a page that cannot be told about is taken to sound still.
    pub fn found(&mut self, tab: TabId, sounds: Option<bool>) {
        if sounds == Some(false)
            && let Some(entry) = self.tabs.get_mut(&tab)
        {
            entry.heard = false;
        }
    }

    /// The tabs whose page the engine heard begin to sound and that tell
    /// of no element that sounds: their page is to be looked in now and
    /// then, until it is found silent.
    pub fn to_look_in(&self) -> impl Iterator<Item = TabId> + '_ {
        self.tabs
            .iter()
            .filter(|(_, media)| media.heard && !media.told.audible)
            .map(|(tab, _)| *tab)
    }

    /// The page of `tab` closed, to sleep or because it stopped working:
    /// nothing plays in it. The tab stays muted.
    pub fn page_gone(&mut self, tab: TabId) {
        if let Some(entry) = self.tabs.get_mut(&tab) {
            entry.told = Told::default();
            entry.heard = false;
            entry.began = 0;
            entry.pictured = false;
        }
    }

    /// `tab` closed: nothing is kept of it.
    pub fn closed(&mut self, tab: TabId) {
        self.tabs.remove(&tab);
    }

    pub fn is_muted(&self, tab: TabId) -> bool {
        self.tabs.get(&tab).is_some_and(|media| media.muted)
    }

    pub fn set_muted(&mut self, tab: TabId, muted: bool) {
        self.tabs.entry(tab).or_default().muted = muted;
    }

    /// The tabs the user muted.
    pub fn muted(&self) -> impl Iterator<Item = TabId> + '_ {
        self.tabs
            .iter()
            .filter(|(_, media)| media.muted)
            .map(|(tab, _)| *tab)
    }

    /// Whether the page of `tab` sounds, as far as is known: muted or not.
    pub fn sounds(&self, tab: TabId) -> bool {
        self.tabs.get(&tab).is_some_and(TabMedia::sounds)
    }

    /// The mark of `tab` in the lists of tabs.
    pub fn sound(&self, tab: TabId) -> Option<Sound> {
        let media = self.tabs.get(&tab)?;
        if media.muted {
            Some(Sound::Muted)
        } else {
            media.sounds().then_some(Sound::Playing)
        }
    }

    /// What the page of `tab` last told.
    pub fn told_of(&self, tab: TabId) -> Option<&Told> {
        self.tabs.get(&tab).map(|media| &media.told)
    }

    /// The tabs the media deck is for, the front first: of those not in
    /// view (`in_view`) that still have something to play, playing or
    /// paused partway, those that play and then those paused, each the
    /// latest to begin playing first.
    pub fn deck(&self, in_view: &[TabId]) -> Vec<TabId> {
        let mut tabs: Vec<_> = self
            .tabs
            .iter()
            .filter(|(tab, media)| !in_view.contains(tab) && media.has_media())
            .collect();
        tabs.sort_by_key(|(_, media)| (Reverse(media.plays()), Reverse(media.began)));
        tabs.into_iter().map(|(tab, _)| *tab).collect()
    }

    /// The tab at the front of the media deck: see [`Playing::deck`].
    pub fn row(&self, in_view: &[TabId]) -> Option<TabId> {
        self.deck(in_view).first().copied()
    }

    /// The user left `tab`, which is no longer in view: whether its video
    /// is to go into picture in picture, as it plays a video with a
    /// picture that is not there yet. It comes back when the tab is gone
    /// back to: see [`Playing::came_back`].
    pub fn left(&mut self, tab: TabId) -> bool {
        let Some(media) = self.tabs.get_mut(&tab) else {
            return false;
        };
        let pictured = media.told.video && media.told.playing && !media.told.picture;
        media.pictured |= pictured;
        pictured
    }

    /// The user came back to `tab`: whether its video is to come back from
    /// picture in picture, having gone there as the tab was left.
    pub fn came_back(&mut self, tab: TabId) -> bool {
        self.tabs
            .get_mut(&tab)
            .is_some_and(|media| std::mem::take(&mut media.pictured))
    }

    /// Forgets the tabs that are not among `tabs`: they closed.
    pub fn keep_only(&mut self, tabs: &HashSet<TabId>) {
        self.tabs.retain(|tab, _| tabs.contains(tab));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(count: u64) -> Vec<TabId> {
        (1..=count).map(TabId::from_u64).collect()
    }

    fn playing(audible: bool) -> Told {
        Told {
            audible,
            playing: true,
            ..Told::default()
        }
    }

    #[test]
    fn a_tab_whose_page_sounds_says_so_until_it_stops() {
        let [tab] = tabs(1)[..] else { unreachable!() };
        let mut media = Playing::default();
        assert_eq!(media.sound(tab), None);
        media.told(tab, playing(true));
        assert_eq!(media.sound(tab), Some(Sound::Playing));
        // Muted by the page itself, it plays and is not heard.
        media.told(tab, playing(false));
        assert_eq!(media.sound(tab), None);
    }

    #[test]
    fn a_muted_tab_says_so_whether_it_sounds_or_not() {
        let [tab] = tabs(1)[..] else { unreachable!() };
        let mut media = Playing::default();
        media.set_muted(tab, true);
        assert_eq!(media.sound(tab), Some(Sound::Muted));
        media.told(tab, playing(true));
        assert_eq!(media.sound(tab), Some(Sound::Muted));
        media.set_muted(tab, false);
        assert_eq!(media.sound(tab), Some(Sound::Playing));
    }

    #[test]
    fn a_tab_stays_muted_as_its_page_closes_and_opens_again() {
        let [tab] = tabs(1)[..] else { unreachable!() };
        let mut media = Playing::default();
        media.told(tab, playing(true));
        media.set_muted(tab, true);
        media.page_gone(tab);
        assert!(media.is_muted(tab));
        assert!(!media.sounds(tab));
        assert_eq!(media.muted().collect::<Vec<_>>(), [tab]);
        media.closed(tab);
        assert!(!media.is_muted(tab));
    }

    #[test]
    fn what_the_engine_heard_lasts_until_the_page_is_found_silent() {
        let [tab] = tabs(1)[..] else { unreachable!() };
        let mut media = Playing::default();
        media.heard(tab);
        assert_eq!(media.sound(tab), Some(Sound::Playing));
        assert_eq!(media.to_look_in().collect::<Vec<_>>(), [tab]);
        // A page that cannot be told about sounds still.
        media.found(tab, None);
        assert!(media.sounds(tab));
        media.found(tab, Some(true));
        assert!(media.sounds(tab));
        media.found(tab, Some(false));
        assert_eq!(media.sound(tab), None);
        assert_eq!(media.to_look_in().count(), 0);
    }

    #[test]
    fn a_page_whose_elements_sound_is_not_looked_in() {
        let [tab] = tabs(1)[..] else { unreachable!() };
        let mut media = Playing::default();
        media.heard(tab);
        media.told(tab, playing(true));
        assert_eq!(media.to_look_in().count(), 0);
    }

    #[test]
    fn the_row_is_for_the_tab_that_last_began_to_play_out_of_view() {
        let [first, second, shown] = tabs(3)[..] else {
            unreachable!()
        };
        let mut media = Playing::default();
        assert_eq!(media.row(&[shown]), None);
        media.told(first, playing(true));
        media.told(second, playing(true));
        assert_eq!(media.row(&[shown]), Some(second));
        // In view, a tab needs no row.
        assert_eq!(media.row(&[second]), Some(first));
        // Playing on does not make it begin again.
        media.told(first, playing(false));
        assert_eq!(media.row(&[shown]), Some(second));
    }

    #[test]
    fn the_deck_puts_what_plays_before_what_is_paused_the_latest_first() {
        let [first, second, third, shown] = tabs(4)[..] else {
            unreachable!()
        };
        let mut media = Playing::default();
        let partway = Told {
            paused: true,
            ..Told::default()
        };
        assert_eq!(media.deck(&[shown]), []);
        media.told(first, playing(true));
        media.told(second, playing(true));
        media.told(third, playing(true));
        assert_eq!(media.deck(&[shown]), [third, second, first]);
        // In view, a tab is not in the deck.
        assert_eq!(media.deck(&[second]), [third, first]);
        // Paused, the latest goes behind those that still play.
        media.told(third, partway);
        assert_eq!(media.deck(&[shown]), [second, first, third]);
        assert_eq!(media.row(&[shown]), Some(second));
    }

    #[test]
    fn a_tab_paused_after_playing_keeps_its_row_and_one_that_never_played_has_none() {
        let [paused, never] = tabs(2)[..] else {
            unreachable!()
        };
        let mut media = Playing::default();
        let partway = Told {
            paused: true,
            ..Told::default()
        };
        media.told(never, partway.clone());
        assert_eq!(media.row(&[]), None);
        media.told(paused, playing(true));
        media.told(paused, partway);
        assert_eq!(media.row(&[]), Some(paused));
        // Its document gone, so is what was paused.
        media.told(paused, Told::default());
        assert_eq!(media.row(&[]), None);
    }

    #[test]
    fn a_tab_whose_page_closed_has_no_row() {
        let [tab] = tabs(1)[..] else { unreachable!() };
        let mut media = Playing::default();
        media.told(tab, playing(true));
        media.page_gone(tab);
        assert_eq!(media.row(&[]), None);
    }

    #[test]
    fn a_video_left_playing_goes_into_picture_and_back() {
        let [tab, still] = tabs(2)[..] else {
            unreachable!()
        };
        let mut media = Playing::default();
        let video = Told {
            video: true,
            ..playing(true)
        };
        media.told(tab, video.clone());
        assert!(media.left(tab));
        assert!(media.came_back(tab));
        assert!(!media.came_back(tab), "once");
        // A paused video stays where it is.
        media.told(
            still,
            Told {
                playing: false,
                paused: true,
                ..video.clone()
            },
        );
        assert!(!media.left(still));
        assert!(!media.came_back(still));
        // One the page put in picture itself is left there.
        media.told(
            tab,
            Told {
                picture: true,
                ..video
            },
        );
        assert!(!media.left(tab));
        assert!(!media.came_back(tab));
    }
}
