// Has the notifications a page shows go to the browser, which shows them as
// the system's own, in place of the window Chromium draws for them.
//
// This runs in each document of the web, in each frame, as the document's
// context is made: before any script of the page. It is a function given
// the function to report with, and it returns two the browser calls:
// `install`, as the document starts loading, and `click`, when the user
// clicks a notification the page showed. Blink adds Chromium's
// `Notification` to the window after the context is made: it is replaced
// once it is there, before the page's first script.
//
// The page's `Notification` is replaced with one that behaves as the web's:
// it is an event target with its title and options, it fires `show`,
// `click`, `close` and `error`, and the page asks for the permission as
// before, with Chromium's own `Notification.permission` and
// `requestPermission`. What it shows, it reports as JSON:
// `{"kind":"show","id":1,"title":"…","body":"…","tag":"…"}`, and
// `{"kind":"close","id":1}` once the page closes it. The notifications of a
// service worker are not these: Chromium still shows them.
(report) => {
  const shown = new Map();
  let last = 0;
  const fire = (target, type, init) => {
    const event = new Event(type, init);
    target.dispatchEvent(event);
    return event;
  };
  const text = (value, fallback) => (value === undefined || value === null ? fallback : String(value));

  // Chromium's own, once there: Blink adds it to the window after the
  // document's context is made, before the document loads.
  let Native = null;

  class Notification extends EventTarget {
    #id;
    constructor(title, options) {
      if (arguments.length === 0) {
        throw new TypeError(
          "Failed to construct 'Notification': 1 argument required, but only 0 present.",
        );
      }
      super();
      const given = options || {};
      const fields = {
        title: String(title),
        body: text(given.body, ''),
        tag: text(given.tag, ''),
        icon: text(given.icon, ''),
        badge: text(given.badge, ''),
        image: text(given.image, ''),
        dir: text(given.dir, 'auto'),
        lang: text(given.lang, ''),
        data: given.data === undefined ? null : given.data,
        silent: given.silent === undefined ? null : Boolean(given.silent),
        requireInteraction: Boolean(given.requireInteraction),
        renotify: Boolean(given.renotify),
        timestamp: Number(given.timestamp) || Date.now(),
        actions: [],
        vibrate: [],
      };
      for (const [name, value] of Object.entries(fields)) {
        Object.defineProperty(this, name, { value, enumerable: true });
      }
      const id = ++last;
      this.#id = id;
      setTimeout(() => {
        if (Native.permission !== 'granted') {
          fire(this, 'error');
          return;
        }
        // One with the tag of one still shown takes its place.
        if (fields.tag) {
          for (const [other, notification] of shown) {
            if (notification.tag === fields.tag) {
              shown.delete(other);
            }
          }
        }
        shown.set(id, this);
        report(
          JSON.stringify({ kind: 'show', id, title: fields.title, body: fields.body, tag: fields.tag }),
        );
        fire(this, 'show');
      }, 0);
    }

    close() {
      if (shown.delete(this.#id)) {
        report(JSON.stringify({ kind: 'close', id: this.#id }));
        fire(this, 'close');
      }
    }

    static get permission() {
      return Native.permission;
    }

    static requestPermission(callback) {
      return Native.requestPermission(callback);
    }

    static get maxActions() {
      return Native.maxActions;
    }
  }

  // `onclick` and the others, as the web has them: one handler each, among
  // the listeners.
  for (const type of ['click', 'show', 'error', 'close']) {
    const handlers = new WeakMap();
    Object.defineProperty(Notification.prototype, 'on' + type, {
      get() {
        return handlers.get(this) || null;
      },
      set(handler) {
        const before = handlers.get(this);
        if (before) {
          this.removeEventListener(type, before);
          handlers.delete(this);
        }
        if (typeof handler === 'function') {
          handlers.set(this, handler);
          this.addEventListener(type, handler);
        }
      },
      enumerable: true,
      configurable: true,
    });
  }
  Object.defineProperty(Notification, 'name', { value: 'Notification' });
  const install = () => {
    if (Native || typeof window.Notification !== 'function') {
      return Boolean(Native);
    }
    Native = window.Notification;
    Object.defineProperty(window, 'Notification', {
      value: Notification,
      writable: true,
      configurable: true,
    });
    return true;
  };
  install();

  return {
    // Puts this `Notification` in the place of Chromium's, if Chromium's
    // is there by now and was not replaced yet. The browser calls it again
    // as the document starts loading.
    install,
    // The user clicked the notification numbered `id`, which is gone from
    // the screen then.
    click(id) {
      const notification = shown.get(Number(id));
      if (notification) {
        shown.delete(Number(id));
        fire(notification, 'click', { cancelable: true });
        fire(notification, 'close');
      }
    },
  };
};
