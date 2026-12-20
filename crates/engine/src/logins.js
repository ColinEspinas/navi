// Hears the login forms of a document, and fills one when the browser asks.
//
// This runs in each document of the web, in each frame, as the document's
// context is made: before any script of the page. It is a function given
// `report`, the engine's way to tell the browser, and it keeps `report` to
// itself: no script of the page can reach it. What it tells is only ever
// heard as the word of the frame it runs in, which the browser names by
// itself; a page that found a way to call it could only say something of
// its own origin.
//
// It tells what the user does, and nothing a script of the page does: an
// event a script made up is not one the user made (`isTrusted`). It takes
// the functions it uses before the page can change them, so that what a
// page adds to its own functions, as some frameworks do, is not in the way.
(report) => {
  'use strict';
  const apply = Reflect.apply;
  // The passkeys of a login field are not offered in Chromium's own list
  // over the field, which would cover the browser's: a page asking for
  // them as the field is used ("conditional" mediation) is told the list
  // cannot show them, and its asking waits until it gives up. The page's
  // own passkey button still asks the system, as it always did.
  const PublicKey = globalThis.PublicKeyCredential;
  const credentials = globalThis.CredentialsContainer;
  if (PublicKey && credentials) {
    const resolved = Promise.resolve.bind(Promise);
    const fenced = (target, name, handler) => {
      const original = target[name];
      if (typeof original === 'function') {
        Object.defineProperty(target, name, {
          value: new Proxy(original, handler),
          writable: true,
          configurable: true,
          enumerable: Object.getOwnPropertyDescriptor(target, name).enumerable,
        });
      }
    };
    fenced(PublicKey, 'isConditionalMediationAvailable', {
      apply: () => resolved(false),
    });
    fenced(PublicKey, 'getClientCapabilities', {
      apply: (original, self, args) =>
        apply(original, self, args).then((capabilities) => {
          capabilities.conditionalGet = false;
          return capabilities;
        }),
    });
    fenced(credentials.prototype, 'get', {
      apply: (original, self, args) => {
        const options = args[0];
        if (!options || options.mediation !== 'conditional' || !options.publicKey) {
          return apply(original, self, args);
        }
        return new Promise((_, refuse) => {
          const signal = options.signal;
          if (!signal) return;
          if (signal.aborted) return refuse(signal.reason);
          signal.addEventListener('abort', () => refuse(signal.reason), { once: true });
        });
      },
    });
  }
  const getter = (prototype, name) => Object.getOwnPropertyDescriptor(prototype, name).get;
  const listen = EventTarget.prototype.addEventListener;
  const dispatch = EventTarget.prototype.dispatchEvent;
  const stringify = JSON.stringify;
  const rectOf = Element.prototype.getBoundingClientRect;
  const closest = Element.prototype.closest;
  const attribute = Element.prototype.getAttribute;
  const contains = Node.prototype.contains;
  const connected = getter(Node.prototype, 'isConnected');
  const inputValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
  const inputType = getter(HTMLInputElement.prototype, 'type');
  const inputForm = getter(HTMLInputElement.prototype, 'form');
  const formElements = getter(HTMLFormElement.prototype, 'elements');
  const allIn = Document.prototype.querySelectorAll;
  const allUnder = Element.prototype.querySelectorAll;
  const clientLeft = getter(Element.prototype, 'clientLeft');
  const clientTop = getter(Element.prototype, 'clientTop');
  const activation = navigator.userActivation;
  const isActive = activation ? getter(UserActivation.prototype, 'isActive') : null;
  const later = window.setTimeout;
  const InputEvent = window.InputEvent;
  const PlainEvent = window.Event;
  const Input = window.HTMLInputElement;
  const Frame = window.HTMLIFrameElement;
  const doc = document;

  // Words that make a field of text the name a login is for.
  const NAMED = /user|login|email|e-mail|account|identifier|phone/i;
  // What a field for a one-time code is named, and what a field so named
  // may be that is not one.
  const CODE = /one[-_ ]?time|\botp\b|totp|2fa|mfa|two[-_ ]?(factor|step)|verif|auth(entication|enticator)?[-_ ]?code|security[-_ ]?code|passcode|\btoken\b|\bcode\b/i;
  const NOT_CODE = /card|cvc|cvv|csc|postal|zip|promo|coupon|voucher|discount|gift|country|area|captcha|invite|referr/i;
  const LONGEST = 1024;

  const tell = (kind, what) => {
    try {
      report(kind, stringify(what));
    } catch (_) {
      // The browser hears nothing, and the page goes on.
    }
  };

  const isInput = (node) => node instanceof Input;
  const typeOf = (input) => apply(inputType, input, []);
  const valueOf = (input) => apply(inputValue.get, input, []);
  const isPassword = (input) => isInput(input) && typeOf(input) === 'password';
  const isText = (input) =>
    isInput(input) && ['text', 'email', 'tel', ''].includes(typeOf(input));
  const autocomplete = (input) => (apply(attribute, input, ['autocomplete']) || '').toLowerCase();
  const shown = (element) => {
    if (!apply(connected, element, [])) return false;
    const rect = apply(rectOf, element, []);
    return rect.width > 0 && rect.height > 0;
  };

  // The fields that go with `input`: those of its form, or of the document
  // when it is in none, in the order of the document.
  const fieldsWith = (input) => {
    const form = apply(inputForm, input, []);
    const all = form ? [...apply(formElements, form, [])] : [...apply(allIn, doc, ['input'])];
    return all.filter((field) => isInput(field) && shown(field));
  };

  // The name and the password of the login `input` is part of, or null
  // when it is part of none. A form that asks for a new password and no
  // other is a form to sign up, or to change it: it is a login all the same
  // for saving, and not one to fill.
  const loginOf = (input) => {
    if (!isInput(input)) return null;
    const fields = fieldsWith(input);
    const passwords = fields.filter(isPassword);
    const password = passwords.find((field) => autocomplete(field) !== 'new-password')
      || passwords[0] || null;
    let username = null;
    const at = password ? fields.indexOf(password) : fields.length;
    for (let i = at - 1; i >= 0; i -= 1) {
      if (isText(fields[i])) {
        username = fields[i];
        break;
      }
    }
    // A form that asks for the name first, and the password on its own
    // page after it.
    if (!password) {
      const named = fields.find((field) => isText(field) && autocomplete(field).includes('username'));
      if (!named) return null;
      username = named;
    }
    return { username, password, fresh: passwords.length > 0
      && passwords.every((field) => autocomplete(field) === 'new-password') };
  };

  // Whether `input` asks for a one-time code: it says so
  // (`autocomplete="one-time-code"`), or reads as one and stands alone,
  // with no password beside it. A code in boxes of one digit each is one
  // field to the browser: see `boxesOf`.
  const isCode = (input) => {
    if (!isInput(input)) return false;
    const type = typeOf(input);
    if (!['text', 'tel', 'number', '', 'password'].includes(type)) return false;
    if (autocomplete(input).includes('one-time-code')) return true;
    if (type === 'password') return false;
    const label = ['name', 'id', 'placeholder', 'aria-label']
      .map((name) => apply(attribute, input, [name]) || '')
      .join(' ');
    if (NOT_CODE.test(label) || !CODE.test(label)) return false;
    return !fieldsWith(input).some(isPassword);
  };

  // The boxes a code is written in from `input`: the field alone, or, when
  // it takes a single character, it and the fields of one character that
  // follow it, one digit each.
  const boxesOf = (input) => {
    if (apply(attribute, input, ['maxlength']) !== '1') return [input];
    const fields = fieldsWith(input);
    const boxes = [];
    for (let i = fields.indexOf(input); i >= 0 && i < fields.length; i += 1) {
      if (apply(attribute, fields[i], ['maxlength']) !== '1') break;
      boxes.push(fields[i]);
    }
    return boxes;
  };

  // What `input` is in its login: its name, its password, a one-time code,
  // or none of them.
  const roleOf = (input) => {
    if (isCode(input)) return 'code';
    const login = loginOf(input);
    if (!login || login.fresh) return null;
    if (input === login.password) return 'password';
    if (input === login.username) {
      // A field of text before a password is a name only when it reads as
      // one, or when nothing else stands between them.
      const label = `${apply(attribute, input, ['name']) || ''} ${apply(attribute, input, ['id']) || ''} ${autocomplete(input)}`;
      return NAMED.test(label) || login.password ? 'username' : null;
    }
    return null;
  };

  const boundsOf = (element) => {
    const rect = apply(rectOf, element, []);
    return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
  };

  // The login field the user was last in, to fill when the browser asks.
  let focused = null;
  let reported = '';

  const told = (login) => {
    const username = login.username ? String(valueOf(login.username)).slice(0, LONGEST) : '';
    const password = login.password ? String(valueOf(login.password)).slice(0, LONGEST) : '';
    return { username, password };
  };

  // Tells the browser that the user signed in with what is in `login`'s
  // fields, once for the same name and password.
  const signedIn = (login) => {
    if (!login || !login.password) return;
    const what = told(login);
    if (!what.password) return;
    const key = `${what.username}\n${what.password}`;
    if (key === reported) return;
    reported = key;
    tell('submit', what);
  };

  // The user went into a frame of this document: where its content starts,
  // for the fields in it to be placed.
  const enteredFrame = (frame) => {
    const rect = apply(rectOf, frame, []);
    tell('frame', {
      x: rect.x + apply(clientLeft, frame, []),
      y: rect.y + apply(clientTop, frame, []),
      width: rect.width,
      height: rect.height,
    });
  };
  // A frame of another site runs apart from this document, which hears
  // only that it lost the focus to it.
  apply(listen, window, ['blur', (event) => {
    if (!event.isTrusted || event.target !== window) return;
    later(() => {
      const active = doc.activeElement;
      if (active instanceof Frame) enteredFrame(active);
    }, 0);
  }, true]);

  apply(listen, window, ['focusin', (event) => {
    if (!event.isTrusted) return;
    const target = event.target;
    if (target instanceof Frame) {
      enteredFrame(target);
      return;
    }
    const role = roleOf(target);
    if (!role) return;
    focused = target;
    // Only what the user did brings the list: not a field a page focused
    // by itself as it loaded.
    if (isActive && !apply(isActive, activation, [])) return;
    tell('focus', { field: role, ...boundsOf(target) });
  }, true]);

  // A press in the field the user is in brings the list back.
  apply(listen, window, ['mousedown', (event) => {
    if (!event.isTrusted || event.target !== focused || !roleOf(focused)) return;
    tell('focus', { field: roleOf(focused), ...boundsOf(focused) });
  }, true]);

  apply(listen, window, ['focusout', (event) => {
    if (event.isTrusted && event.target === focused) tell('leave', {});
  }, true]);

  // The field moves away from where the list was: the list goes.
  const moved = (event) => {
    if (event.isTrusted && focused) tell('leave', {});
  };
  apply(listen, window, ['scroll', moved, true]);
  apply(listen, window, ['resize', moved, true]);

  // A form with a password is sent.
  apply(listen, window, ['submit', (event) => {
    if (!event.isTrusted) return;
    const form = event.target;
    const password = [...apply(allUnder, form, ['input'])].find(
      (field) => isPassword(field) && valueOf(field),
    );
    if (password) signedIn(loginOf(password));
  }, true]);

  // Many pages sign in without sending a form: a script sends what was
  // typed when a button is pressed, or Enter, and then the page goes, or
  // the form does. What is in the fields at that moment is kept, and told
  // once the form or the page is gone.
  let pending = null;
  const settle = () => {
    if (!pending) return;
    const { login, what } = pending;
    const gone = !login.password || !shown(login.password);
    if (gone) {
      pending = null;
      const key = `${what.username}\n${what.password}`;
      if (what.password && key !== reported) {
        reported = key;
        tell('submit', what);
      }
    }
  };
  const maybeSigningIn = (field) => {
    const login = loginOf(field);
    if (!login || !login.password || !valueOf(login.password)) return;
    pending = { login, what: told(login) };
    later(settle, 1500);
    later(settle, 4000);
  };
  apply(listen, window, ['click', (event) => {
    if (!event.isTrusted) return;
    const button = apply(closest, event.target, ['button, input[type=submit], input[type=button], [role=button]']);
    if (!button) return;
    const form = apply(closest, button, ['form']);
    const field = form
      ? [...apply(allUnder, form, ['input'])].find(isPassword)
      : (focused && isPassword(focused) ? focused : [...apply(allIn, doc, ['input'])].find(isPassword));
    if (field) maybeSigningIn(field);
  }, true]);
  apply(listen, window, ['keydown', (event) => {
    if (event.isTrusted && event.key === 'Enter' && isInput(event.target) && roleOf(event.target)) {
      maybeSigningIn(event.target);
    }
  }, true]);
  apply(listen, window, ['pagehide', () => {
    if (!pending) return;
    const { what } = pending;
    pending = null;
    const key = `${what.username}\n${what.password}`;
    if (what.password && key !== reported) {
      reported = key;
      tell('submit', what);
    }
  }, true]);

  // Writes `value` in `input` as typing would: the page's scripts, and the
  // frameworks that keep what a field holds, hear it.
  const write = (input, value) => {
    apply(inputValue.set, input, [value]);
    apply(dispatch, input, [new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertReplacementText' })]);
    apply(dispatch, input, [new PlainEvent('change', { bubbles: true })]);
  };

  return {
    // Fills the login the user was last in with what the browser gives,
    // when this document is still of the origin it was chosen for: its
    // name and password, or, when `kind` is `code`, the one-time code
    // given as the password, in the field of codes the user was in.
    fill(username, password, origin, kind) {
      if (window.location.origin !== origin) return false;
      const field = focused && apply(connected, focused, []) ? focused : doc.activeElement;
      if (!isInput(field) || !apply(contains, doc, [field])) return false;
      if (kind === 'code') {
        if (!isCode(field)) return false;
        const boxes = boxesOf(field);
        if (boxes.length === 1) {
          write(field, password);
        } else {
          boxes.slice(0, password.length).forEach((box, at) => write(box, password[at]));
        }
        return true;
      }
      const login = loginOf(field);
      if (!login) return false;
      if (login.username && username) write(login.username, username);
      if (login.password) write(login.password, password);
      return true;
    },
  };
}
