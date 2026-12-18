// Tells the browser what the media elements of a document do, and plays or
// pauses them when the browser asks.
//
// This runs in each document of the web, in each frame, as the document's
// context is made: before any script of the page. It is a function given
// `report`, the engine's way to tell the browser, and it keeps `report` to
// itself. What it tells is heard as the word of the frame it runs in, and
// only says what plays there: the browser shows it, and takes no other step
// from it.
//
// It hears the media elements of the document through the events they send
// as they play, pause, end or change their volume, caught on the window
// before the page sees them. An element that is not in the document, or is
// in a shadow tree, sends them nowhere the window hears: it is not known
// here, and the engine has other ways to tell that a page sounds. It takes
// the functions it uses before the page can change them, but for those of
// the Media Session and of picture in picture: Chromium puts those in the
// document after this has run, and they are found as first needed. A page
// that changed them by then changes no more than the title shown.
(report) => {
  'use strict';
  const apply = Reflect.apply;
  const getter = (prototype, name) => Object.getOwnPropertyDescriptor(prototype, name).get;
  const listen = EventTarget.prototype.addEventListener;
  const stringify = JSON.stringify;
  const later = window.setTimeout;
  const Media = window.HTMLMediaElement;
  const Video = window.HTMLVideoElement;
  const paused = getter(Media.prototype, 'paused');
  const ended = getter(Media.prototype, 'ended');
  const muted = getter(Media.prototype, 'muted');
  const volume = getter(Media.prototype, 'volume');
  const currentTime = getter(Media.prototype, 'currentTime');
  const videoWidth = getter(Video.prototype, 'videoWidth');
  const connected = getter(Node.prototype, 'isConnected');
  const play = Media.prototype.play;
  const pause = Media.prototype.pause;
  const prototypeOf = Object.getPrototypeOf;
  const doc = document;
  const nav = navigator;
  // The getter `name` of what `of` gives, or of its prototypes; found once.
  const lazyGetter = (of, name) => {
    let found;
    return (object) => {
      if (found === undefined) {
        found = null;
        for (let prototype = of(); prototype; prototype = prototypeOf(prototype)) {
          const descriptor = Object.getOwnPropertyDescriptor(prototype, name);
          if (descriptor) {
            found = descriptor.get || null;
            break;
          }
        }
      }
      return found && object != null ? apply(found, object, []) : null;
    };
  };
  const inPicture = lazyGetter(() => prototypeOf(doc), 'pictureInPictureElement');
  const sessionOf = lazyGetter(() => prototypeOf(nav), 'mediaSession');
  const metadataOf = lazyGetter(() => window.MediaSession && MediaSession.prototype, 'metadata');
  const titleOf = lazyGetter(() => window.MediaMetadata && MediaMetadata.prototype, 'title');
  const artistOf = lazyGetter(() => window.MediaMetadata && MediaMetadata.prototype, 'artist');
  const LONGEST = 300;

  // The elements heard of, and the one that last started to play.
  const known = new Set();
  let lastPlayed = null;
  // What this script paused for the browser: what playing again resumes.
  let pausedHere = [];

  const plays = (media) => !apply(paused, media, []) && !apply(ended, media, []);
  // Paused partway: it can go on from there.
  const resumable = (media) =>
    apply(paused, media, []) && !apply(ended, media, []) && apply(currentTime, media, []) > 0;
  const words = (text) => (typeof text === 'string' && text ? text.slice(0, LONGEST) : null);

  const state = () => {
    const what = { audible: false, playing: false, paused: false, video: false };
    for (const media of known) {
      if (!apply(connected, media, []) && apply(paused, media, [])) {
        known.delete(media);
        continue;
      }
      if (plays(media)) {
        what.playing = true;
        if (!apply(muted, media, []) && apply(volume, media, []) > 0) what.audible = true;
        if (media instanceof Video && apply(videoWidth, media, []) > 0) what.video = true;
      } else if (resumable(media)) {
        what.paused = true;
      }
    }
    what.picture = Boolean(inPicture(doc));
    const metadata = metadataOf(sessionOf(nav));
    if (metadata) {
      what.title = words(titleOf(metadata));
      what.artist = words(artistOf(metadata));
    }
    return what;
  };

  // Tells the browser what plays, once the events of a moment are over,
  // and only when it changed. While something plays it looks again now and
  // then: a page names what it plays without any event.
  let told = '';
  let waiting = false;
  let watching = false;
  const tell = () => {
    if (waiting) return;
    waiting = true;
    later(() => {
      waiting = false;
      let what;
      try {
        what = state();
      } catch (_) {
        return;
      }
      const text = stringify(what);
      if (text !== told) {
        told = text;
        try {
          report(text);
        } catch (_) {
          // The browser hears nothing, and the page goes on.
        }
      }
      if (what.playing && !watching) {
        watching = true;
        later(() => {
          watching = false;
          tell();
        }, 5000);
      }
    }, 50);
  };

  const heard = (event) => {
    const media = event.target;
    if (media instanceof Media) {
      known.add(media);
      if (event.type === 'play') lastPlayed = media;
    }
    tell();
  };
  for (const type of [
    'play',
    'playing',
    'pause',
    'ended',
    'emptied',
    'volumechange',
    'loadedmetadata',
    'enterpictureinpicture',
    'leavepictureinpicture',
  ]) {
    apply(listen, window, [type, heard, true]);
  }
  // A document that goes has nothing playing any more.
  apply(listen, window, [
    'pagehide',
    () => {
      known.clear();
      told = '';
      try {
        report(stringify({ audible: false, playing: false, paused: false, video: false, picture: false }));
      } catch (_) {
        // Nothing to tell it with.
      }
    },
    true,
  ]);

  return {
    // Pauses what plays, or plays again what was paused: from here when
    // there is any, otherwise the element that last started.
    control(action) {
      if (action === 'pause') {
        pausedHere = [...known].filter(plays);
        for (const media of pausedHere) apply(pause, media, []);
        return;
      }
      if (action !== 'play') return;
      let again = pausedHere.filter((media) => apply(connected, media, []) && resumable(media));
      if (!again.length && lastPlayed && apply(connected, lastPlayed, []) && !plays(lastPlayed)) {
        again = [lastPlayed];
      }
      if (!again.length) again = [...known].filter(resumable).slice(0, 1);
      pausedHere = [];
      for (const media of again) {
        try {
          apply(play, media, []).catch(() => {});
        } catch (_) {
          // It cannot play now.
        }
      }
    },
  };
}
