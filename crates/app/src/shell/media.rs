//! What plays in the window's tabs: the mark a tab carries while its page
//! sounds or while it is muted, muting, the row at the foot of the sidebar
//! for what plays out of view, and picture in picture. What is true of each
//! tab is [`Playing`]'s to say; this is where the engine's word comes in and
//! the user's asks go out.
//!
//! The engine tells what the media elements of each page do. Where it is
//! also told when a page begins to sound whatever plays it
//! ([`engine::TELLS_AUDIBLE`]), it is not told when that sound ends: a tab
//! so heard, whose elements tell of no sound, has its page looked in every
//! few seconds ([`Engine::listen`]) until it is found silent, and only
//! while that lasts.
//!
//! A tab whose page sounds stays awake, however long it goes unseen: see
//! [`super::sleeping`].
//!
//! With the setting on, a video that plays goes into picture in picture
//! when its tab is left, and comes back when it is gone back to, as in
//! Arc. Picture in picture needs the user's say-so in the page: the engine
//! gives it, as the user did switch tabs.
//!
//! [`Engine::listen`]: engine::Engine::listen

use super::Shell;
use crate::site_icons::SiteIcons;
use crate::{media_row::MediaRow, tab_face::TabFace};
use browser_core::{
    TabId, address,
    media::{Playing, Told},
};
use engine::{Media, MediaControl, Sound};
use gpui::{App, Context, Task};
use std::{collections::HashSet, time::Duration};

/// How often a page heard to sound is looked in again.
const LOOK_EVERY: Duration = Duration::from_secs(3);

/// What a window keeps of what plays in its tabs.
#[derive(Default)]
pub(super) struct WindowMedia {
    playing: Playing,
    /// The timer that has the window look in the pages heard to sound.
    looking: Option<Task<()>>,
    /// The tabs in view when the window last settled.
    in_view: Vec<TabId>,
}

fn told(media: Media) -> Told {
    Told {
        audible: media.audible,
        playing: media.playing,
        paused: media.paused,
        video: media.video,
        picture: media.picture,
        title: media.title,
        artist: media.artist,
    }
}

impl Shell {
    /// The page of `tab` told what its media elements do.
    pub(super) fn media_told(&mut self, tab: TabId, media: Media, cx: &mut Context<Self>) {
        self.media.playing.told(tab, told(media));
        self.look_in_heard(cx);
    }

    /// The engine heard the page of `tab` begin to sound.
    pub(super) fn media_heard(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.media.playing.heard(tab);
        self.look_in_heard(cx);
    }

    /// The engine found what plays in the page of `tab`, whoever asked.
    pub(super) fn media_found(&mut self, tab: TabId, sound: Sound) {
        self.media.playing.found(
            tab,
            match sound {
                Sound::Playing => Some(true),
                Sound::Silent => Some(false),
                Sound::Unknown => None,
            },
        );
    }

    /// The page of `tab` closed: nothing plays in it any more.
    pub(super) fn media_page_gone(&mut self, tab: TabId) {
        self.media.playing.page_gone(tab);
    }

    /// Whether the page of `tab` sounds, as far as the window knows without
    /// asking it.
    pub(super) fn sounds(&self, tab: TabId) -> bool {
        self.media.playing.sounds(tab)
    }

    /// Mutes `tab`, or lets it be heard again.
    pub(super) fn toggle_muted(&mut self, tab: TabId) {
        let muted = !self.media.playing.is_muted(tab);
        self.media.playing.set_muted(tab, muted);
        self.pages.mute(tab, muted);
    }

    pub(super) fn is_muted(&self, tab: TabId) -> bool {
        self.media.playing.is_muted(tab)
    }

    /// Has the media of `tab` play or pause.
    pub(super) fn control_media(&mut self, tab: TabId, control: MediaControl) {
        self.pages.control_media(tab, control);
    }

    /// Has the window look in the pages heard to sound every few seconds,
    /// for as long as there are any.
    fn look_in_heard(&mut self, cx: &mut Context<Self>) {
        if self.media.looking.is_some() || self.media.playing.to_look_in().next().is_none() {
            return;
        }
        let handle = self.handle;
        self.media.looking = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(LOOK_EVERY).await;
            // The window may have closed meanwhile.
            let _ = handle.update(cx, |shell, _, cx| {
                shell.media.looking = None;
                let heard: Vec<TabId> = shell.media.playing.to_look_in().collect();
                for tab in heard {
                    if !shell.pages.listen(tab) {
                        shell.media.playing.page_gone(tab);
                    }
                }
                shell.look_in_heard(cx);
            });
        }));
    }

    /// The window settled: forgets the tabs that closed, and has the video
    /// of a tab just left go into picture in picture, and that of a tab
    /// gone back to come back from there, when the settings say.
    pub(super) fn media_follow_view(&mut self, cx: &App) {
        let tabs: HashSet<TabId> = self
            .session
            .all_tabs()
            .chain(self.session.peeks())
            .map(|tab| tab.id())
            .collect();
        self.media.playing.keep_only(&tabs);
        let mut in_view = self.session.shown_tabs();
        in_view.extend(self.session.in_view_id());
        let was = std::mem::replace(&mut self.media.in_view, in_view.clone());
        if !self.browser.read(cx).settings().picture_in_picture_on_leave {
            return;
        }
        for left in was.iter().filter(|tab| !in_view.contains(tab)) {
            if self.media.playing.left(*left) {
                log::debug!("{left:?} was left playing a video: it goes into picture in picture");
                self.pages.picture_in_picture(*left, true);
            }
        }
        for back in in_view.iter().filter(|tab| !was.contains(tab)) {
            if self.media.playing.came_back(*back) {
                self.pages.picture_in_picture(*back, false);
            }
        }
    }

    /// Gives each face the mark of what its tab plays.
    pub(super) fn mark_sound(&self, faces: &mut [TabFace]) {
        for face in faces {
            face.sound = self.media.playing.sound(face.id);
        }
    }

    /// The row at the foot of the sidebar, for what plays out of view.
    /// The cards of the media deck, the front first: see [`Playing::deck`].
    pub(super) fn media_deck(&self, icons: &SiteIcons) -> Vec<MediaRow> {
        self.media
            .playing
            .deck(&self.media.in_view)
            .into_iter()
            .filter_map(|tab| self.media_row(tab, icons))
            .collect()
    }

    fn media_row(&self, tab: TabId, icons: &SiteIcons) -> Option<MediaRow> {
        let face = TabFace::of(self.session.tab(tab)?, None, icons);
        let told = self.media.playing.told_of(tab)?;
        let site = self
            .session
            .tab(tab)
            .map(|tab| address::site_of(tab.url()).to_string())
            .unwrap_or_default();
        // What the page says plays, by whom; or the page, on its site.
        let (title, detail) = match &told.title {
            Some(title) => (
                title.clone(),
                told.artist.clone().unwrap_or_else(|| site.clone()),
            ),
            None => (face.title.to_string(), site),
        };
        Some(MediaRow {
            face,
            title: title.into(),
            detail: detail.into(),
            playing: told.playing,
            can_play: told.playing || told.paused,
            muted: self.media.playing.is_muted(tab),
        })
    }
}
