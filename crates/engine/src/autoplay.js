// Keeps media from starting by itself in the documents of the sites where
// the user blocked autoplay: nothing plays, muted or not, before the user
// has interacted with the frame it is in.
//
// This runs in each document of the web, in each frame, as the document's
// context is made: before any script of the page. It is a function given
// the sites where autoplay is blocked, as the browser names sites: a host
// without `www.`, with its port. What counts is the site of the page the
// user is on, the top of the frames: an embedded player follows the rule of
// the page that embeds it. Elsewhere it does nothing, and Chromium's own
// rule holds: what plays by itself starts muted.
//
// A media element is kept from playing in two ways: the page's own call to
// `play()` is refused as Chromium refuses it, and what starts by other
// means, as an element with `autoplay` does, is paused as soon as it does.
(blocked) => {
  const origins = location.ancestorOrigins;
  const top = origins && origins.length ? origins[origins.length - 1] : location.origin;
  let site;
  try {
    site = new URL(top).host.replace(/^www\./, '');
  } catch {
    return;
  }
  if (!blocked.includes(site)) {
    return;
  }
  const activation = navigator.userActivation;
  const allowed = () => Boolean(activation && activation.hasBeenActive);
  const Media = HTMLMediaElement.prototype;
  const play = Media.play;
  const pause = Media.pause;
  const Refusal = DOMException;
  const reject = Promise.reject.bind(Promise);
  Media.play = function () {
    if (allowed()) {
      return play.apply(this, arguments);
    }
    return reject(
      new Refusal(
        "play() failed because the user didn't interact with the document first.",
        'NotAllowedError',
      ),
    );
  };
  // `play` does not bubble: it is heard on its way down to the element.
  window.addEventListener(
    'play',
    (event) => {
      const element = event.target;
      if (element instanceof HTMLMediaElement && !allowed()) {
        pause.call(element);
      }
    },
    true,
  );
};
