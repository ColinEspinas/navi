//! What plays in pages, as their documents tell, and playing or pausing it.
//!
//! A script, `media.js`, runs in every document of the web, in every frame,
//! as [`crate::logins`]'s does and through the same renderer: it tells the
//! browser, with a process message, what the media elements of its document
//! do, each time that changes. The browser keeps what each frame of a page
//! last told and tells the application what plays in the page as a whole
//! (see `playing`). A frame's word is about itself only: it cannot speak
//! for another, and what it says is shown and nothing more.
//!
//! The other way, the browser has a frame play or pause its media with a
//! message the script hears.
//!
//! This file reads what comes and puts the frames together. Nothing in it
//! touches CEF.

use crate::Media;
use serde::Deserialize;
use std::collections::HashMap;

/// The script run in each document.
pub const SCRIPT: &str = include_str!("media.js");

/// The name the script is known by in the developer tools of a page.
pub const SCRIPT_NAME: &str = "navi-internal://media.js";

/// The name of the messages the renderer sends: what plays in the frame,
/// as JSON.
pub const REPORT: &str = "navi-media-report";

/// The name of the message that has a frame play or pause: `play` or
/// `pause`.
pub const CONTROL: &str = "navi-media-control";

/// The longest report read, in bytes.
const REPORT_LIMIT: usize = 4 * 1024;
/// The longest title or name read, in characters.
const LONGEST: usize = 300;

/// What a frame tells of its media.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct FrameMedia {
    /// An element plays, unmuted and with some volume.
    pub audible: bool,
    /// An element plays, heard or not.
    pub playing: bool,
    /// An element was paused partway and can go on.
    pub paused: bool,
    /// A video plays, with a picture.
    pub video: bool,
    /// The document shows a video in picture in picture.
    pub picture: bool,
    /// What the document says plays, through the Media Session API.
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// Reads what a frame told. `None` when it is not what the script sends.
pub fn read(report: &str) -> Option<FrameMedia> {
    if report.len() > REPORT_LIMIT {
        return None;
    }
    let mut media: FrameMedia = serde_json::from_str(report).ok()?;
    let tidy = |text: Option<String>| {
        text.map(|text| text.trim().chars().take(LONGEST).collect::<String>())
            .filter(|text| !text.is_empty())
    };
    media.title = tidy(media.title);
    media.artist = tidy(media.artist);
    Some(media)
}

/// What the frames of one page last told, by frame.
#[derive(Debug, Default)]
pub struct Frames {
    frames: HashMap<String, (bool, FrameMedia)>,
    /// What the application was last told.
    told: Media,
}

impl Frames {
    /// The frame `frame`, the page's own when `main`, told `media`. Gives
    /// what plays in the page now, when that changed.
    pub fn told(&mut self, frame: &str, main: bool, media: FrameMedia) -> Option<Media> {
        if media == FrameMedia::default() {
            self.frames.remove(frame);
        } else {
            self.frames.insert(frame.to_string(), (main, media));
        }
        self.changed()
    }

    /// A frame has another document, or is gone: what it told is over.
    pub fn forget(&mut self, frame: &str) -> Option<Media> {
        self.frames.remove(frame);
        self.changed()
    }

    /// The frames that have media of this kind: those to have play or pause.
    pub fn with(&self, kind: impl Fn(&FrameMedia) -> bool) -> Vec<String> {
        self.frames
            .iter()
            .filter(|(_, (_, media))| kind(media))
            .map(|(frame, _)| frame.clone())
            .collect()
    }

    fn changed(&mut self) -> Option<Media> {
        let media = self.media();
        (media != self.told).then(|| {
            self.told = media.clone();
            media
        })
    }

    /// What plays in the page: in any of its frames. What plays is named by
    /// the page's own document when it names it, and otherwise by a frame
    /// that plays, as a player of another site embedded in the page.
    fn media(&self) -> Media {
        let all = self.frames.values();
        let any = |kind: fn(&FrameMedia) -> bool| all.clone().any(|(_, media)| kind(media));
        let named = all
            .clone()
            .filter(|(_, media)| media.title.is_some())
            .min_by_key(|(main, media)| (!main, !media.playing))
            .map(|(_, media)| media);
        Media {
            audible: any(|media| media.audible),
            playing: any(|media| media.playing),
            paused: any(|media| media.paused),
            video: any(|media| media.video),
            picture: any(|media| media.picture),
            title: named.and_then(|media| media.title.clone()),
            artist: named.and_then(|media| media.artist.clone()),
        }
    }
}

/// Has the video that plays in a document go into picture in picture, or
/// come back from it when one is there: the largest video that plays, in
/// the document or in the frames read from it. Run as if the user asked, as
/// browsers allow picture in picture only then.
pub const PICTURE_IN_PICTURE: &str = "(() => { \
     if (document.pictureInPictureElement) { document.exitPictureInPicture(); return 'left'; } \
     const videos = []; \
     const look = frame => { \
       let document; \
       try { document = frame.document; } catch { return; } \
       if (!document) return; \
       videos.push(...document.querySelectorAll('video')); \
       for (let i = 0; i < frame.frames.length; i += 1) look(frame.frames[i]); \
     }; \
     look(window); \
     const size = video => video.videoWidth * video.videoHeight; \
     const shown = videos.filter(video => size(video) > 0 && !video.disablePictureInPicture); \
     const playing = shown.filter(video => !video.paused && !video.ended); \
     const video = (playing.length ? playing : shown).sort((a, b) => size(b) - size(a))[0]; \
     if (!video) return 'none'; \
     video.requestPictureInPicture().catch(() => {}); \
     return 'entered'; })()";

/// Has the document come back from picture in picture, if it is in it.
pub const LEAVE_PICTURE_IN_PICTURE: &str = "document.pictureInPictureElement \
     ? (document.exitPictureInPicture(), 'left') : 'none'";

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(audible: bool) -> FrameMedia {
        FrameMedia {
            audible,
            playing: true,
            ..FrameMedia::default()
        }
    }

    #[test]
    fn a_report_is_read_and_its_words_trimmed() {
        let media = read(
            r#"{"audible":true,"playing":true,"paused":false,"video":false,"picture":false,"title":"  Song  ","artist":""}"#,
        )
        .expect("read");
        assert!(media.audible && media.playing);
        assert_eq!(media.title.as_deref(), Some("Song"));
        assert_eq!(media.artist, None);
    }

    #[test]
    fn what_is_not_a_report_is_not_read() {
        assert_eq!(read("not json"), None);
        assert_eq!(
            read(&format!(r#"{{"title":"{}"}}"#, "a".repeat(5000))),
            None
        );
    }

    #[test]
    fn a_long_title_is_cut() {
        let media = read(&format!(r#"{{"title":"{}"}}"#, "é".repeat(400))).expect("read");
        assert_eq!(
            media.title.map(|title| title.chars().count()),
            Some(LONGEST)
        );
    }

    #[test]
    fn the_page_plays_when_any_of_its_frames_does() {
        let mut frames = Frames::default();
        let told = frames.told("main", true, FrameMedia::default());
        assert_eq!(told, None, "nothing changed");
        let told = frames.told("embed", false, playing(true)).expect("changed");
        assert!(told.audible && told.playing);
        // The same again tells nothing.
        assert_eq!(frames.told("embed", false, playing(true)), None);
        // The page plays and sounds as it did: the embedded player sounds.
        assert_eq!(frames.told("main", true, playing(false)), None);
        let told = frames.forget("embed").expect("changed");
        assert!(told.playing && !told.audible);
    }

    #[test]
    fn a_frame_that_tells_nothing_plays_is_let_go() {
        let mut frames = Frames::default();
        frames.told("embed", false, playing(true));
        let told = frames
            .told("embed", false, FrameMedia::default())
            .expect("changed");
        assert_eq!(told, Media::default());
        assert!(frames.with(|_| true).is_empty());
    }

    #[test]
    fn the_page_s_own_name_for_what_plays_comes_first() {
        let mut frames = Frames::default();
        let named = |title: &str, playing: bool| FrameMedia {
            playing,
            title: Some(title.to_string()),
            ..FrameMedia::default()
        };
        frames.told("embed", false, named("Embedded", true));
        assert_eq!(
            frames
                .told("main", true, named("Page", false))
                .and_then(|media| media.title),
            Some("Page".to_string())
        );
        frames.forget("main");
        assert_eq!(frames.told.title.as_deref(), Some("Embedded"));
    }

    #[test]
    fn the_frames_to_control_are_those_with_media_of_the_kind() {
        let mut frames = Frames::default();
        frames.told("a", true, playing(true));
        frames.told(
            "b",
            false,
            FrameMedia {
                paused: true,
                ..FrameMedia::default()
            },
        );
        assert_eq!(frames.with(|media| media.playing), ["a"]);
        assert_eq!(frames.with(|media| media.paused), ["b"]);
    }
}
