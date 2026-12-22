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
//
// `tellApart` is `login_fields.js`: what the fields of a form are to a
// login.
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
  const inputLabels = getter(HTMLInputElement.prototype, 'labels');
  const inputDisabled = getter(HTMLInputElement.prototype, 'disabled');
  const inputReadOnly = getter(HTMLInputElement.prototype, 'readOnly');
  const formElements = getter(HTMLFormElement.prototype, 'elements');
  const textOf = getter(Node.prototype, 'textContent');
  const allIn = Document.prototype.querySelectorAll;
  const allUnder = Element.prototype.querySelectorAll;
  const clientLeft = getter(Element.prototype, 'clientLeft');
  const clientTop = getter(Element.prototype, 'clientTop');
  const hasAttribute = Element.prototype.hasAttribute;
  const matches = Element.prototype.matches;
  const activation = navigator.userActivation;
  const isActive = activation ? getter(UserActivation.prototype, 'isActive') : null;
  const later = window.setTimeout;
  const every = window.setInterval;
  const stop = window.clearInterval;
  const InputEvent = window.InputEvent;
  const PlainEvent = window.Event;
  const Input = window.HTMLInputElement;
  const Frame = window.HTMLIFrameElement;
  const doc = document;
  // How the server answered with this document, as HTTP has it: 0 when it
  // is not known. It is asked once the document is there: before, its
  // answer is not noted.
  const timing = performance;
  const entriesOf = Performance.prototype.getEntriesByType;
  const responseStatus = window.PerformanceResourceTiming
    && Object.getOwnPropertyDescriptor(PerformanceResourceTiming.prototype, 'responseStatus');
  const status = () => {
    const [navigation] = apply(entriesOf, timing, ['navigation']);
    return (navigation && responseStatus && apply(responseStatus.get, navigation, [])) || 0;
  };

  const LONGEST = 1024;
  const { classify, rowOf, isCode, isPassword, rulesOfPattern } = tellApart();

  const tell = (kind, what) => {
    try {
      report(kind, stringify(what));
    } catch (_) {
      // The browser hears nothing, and the page goes on.
    }
  };

  const isInput = (node) => node instanceof Input;
  const typeOf = (input) => apply(inputType, input, []);
  const valueOf = (input) => String(apply(inputValue.get, input, []));
  const attributeOf = (input, name) => apply(attribute, input, [name]) || '';
  const numberOf = (input, name) => {
    const number = parseInt(attributeOf(input, name), 10);
    return number >= 0 ? number : -1;
  };
  const shown = (element) => {
    if (!apply(connected, element, [])) return false;
    const rect = apply(rectOf, element, []);
    return rect.width > 0 && rect.height > 0;
  };
  const short = (text, most) => (text || '').replace(/\s+/g, ' ').trim().slice(0, most);

  // The fields that were ever a password's: a button of the page that shows
  // what is in one makes it a field of text, and it stays what it was.
  const masked = new WeakSet();

  // `input`, as `login_fields.js` has fields described.
  const described = (input) => {
    const type = typeOf(input);
    if (type === 'password') masked.add(input);
    const labels = [...(apply(inputLabels, input, []) || [])].slice(0, 3);
    const label = [
      ...labels.map((element) => apply(textOf, element, [])),
      attributeOf(input, 'aria-label'),
      attributeOf(input, 'placeholder'),
    ];
    return {
      type,
      autocomplete: attributeOf(input, 'autocomplete').toLowerCase(),
      name: attributeOf(input, 'name').slice(0, 200),
      id: attributeOf(input, 'id').slice(0, 200),
      label: short(label.join(' '), 300),
      maxlength: numberOf(input, 'maxlength'),
      width: apply(rectOf, input, []).width,
      value: valueOf(input),
      masked: type === 'text' && masked.has(input),
      inputmode: attributeOf(input, 'inputmode').toLowerCase(),
    };
  };

  // What `form` says around its fields: how it and its buttons are named,
  // and its heading, or the document's when it has none.
  const about = (form) => {
    const under = (selector) =>
      form ? [...apply(allUnder, form, [selector])] : [...apply(allIn, doc, [selector])];
    const said = under('h1, h2, h3, legend, [role=heading]').filter(shown).slice(0, 2);
    const headings = said.length > 0
      ? said
      : [...apply(allIn, doc, ['h1, h2, [role=heading]'])].filter(shown).slice(0, 2);
    const buttons = under('button, input[type=submit]').filter(shown).slice(0, 6);
    return [
      ...(form ? ['id', 'name', 'action', 'aria-label'].map((name) => attributeOf(form, name).split('?')[0]) : []),
      ...headings.map((heading) => short(apply(textOf, heading, []), 120)),
      ...buttons.map((button) => short(isInput(button) ? valueOf(button) : apply(textOf, button, []), 60)),
      window.location.pathname,
    ].join(' ').slice(0, 1200);
  };

  // The form `input` is part of: its fields that show, in the order of the
  // document, and what each is. The fields in no form are one.
  const formWith = (input) => {
    const form = apply(inputForm, input, []);
    const all = form ? [...apply(formElements, form, [])] : [...apply(allIn, doc, ['input'])]
      .filter((field) => !apply(inputForm, field, []));
    const inputs = all.filter((field) => isInput(field) && shown(field));
    const fields = inputs.map(described);
    const said = about(form);
    const what = classify(fields, said);
    const at = (place) => (place < 0 ? null : inputs[place]);
    return {
      form,
      all,
      inputs,
      fields,
      said,
      kind: what.kind,
      username: at(what.username),
      current: at(what.current),
      fresh: at(what.fresh),
      confirm: at(what.confirm),
    };
  };

  // The boxes a code is written in from `input`: the row it is in, one
  // character each, or the field alone.
  const boxesOf = (input) => {
    const { inputs, fields, said } = formWith(input);
    const at = inputs.indexOf(input);
    if (at < 0) return null;
    const row = rowOf(fields, at, said);
    if (row) return row.map((place) => inputs[place]);
    return isCode(fields[at], fields) ? [input] : null;
  };

  // What `input` is in its form: `username`, `password` (the current one),
  // `new` (the one it is to have, or that again), `code`, or null.
  const roleOf = (input) => {
    if (!isInput(input)) return null;
    if (boxesOf(input)) return 'code';
    const login = formWith(input);
    if (input === login.current) return 'password';
    if (input === login.fresh || input === login.confirm) return 'new';
    // The name of an account being made is not one that is saved.
    return input === login.username && login.kind !== 'signup' ? 'username' : null;
  };

  const boundsOf = (element) => {
    const rect = apply(rectOf, element, []);
    return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
  };

  // The name in `login`: what is in its field, or in one the page keeps out
  // of sight for the managers, as pages that ask it a step before do.
  const nameIn = (login) => {
    if (login.username) return valueOf(login.username).slice(0, LONGEST);
    const hidden = login.all.find(
      (field) => isInput(field) && !shown(field) && valueOf(field)
        && ['text', 'email', 'hidden'].includes(typeOf(field))
        && attributeOf(field, 'autocomplete').toLowerCase().split(/\s+/).includes('username'),
    );
    return hidden ? valueOf(hidden).slice(0, LONGEST) : '';
  };

  // The login field the user was last in, to fill when the browser asks.
  let focused = null;
  // The strong password written in a form, for as long as it is there.
  let strong = null;

  const holdsStrong = (input) =>
    strong && (input === strong.fresh || input === strong.confirm) && valueOf(strong.fresh) !== '';

  // Tells that the user is in `input`, for the browser to offer what it
  // has: what is asked of a new password goes with it.
  const entered = (input, role) => {
    if (role !== 'new') return tell('focus', { field: role, ...boundsOf(input) });
    const login = formWith(input);
    if (holdsStrong(input)) {
      return tell('strong', {
        username: nameIn(login),
        password: valueOf(strong.fresh).slice(0, LONGEST),
        ...boundsOf(input),
      });
    }
    // What the user began to type is theirs: nothing is laid over it.
    if (valueOf(input) !== '') return undefined;
    const fields = [login.fresh, login.confirm].filter(Boolean);
    const said = (name) => fields.map((field) => attributeOf(field, name)).find(Boolean) || '';
    const min = Math.max(...fields.map((field) => numberOf(field, 'minlength')));
    const maxes = fields.map((field) => numberOf(field, 'maxlength')).filter((max) => max > 0);
    const max = maxes.length > 0 ? Math.min(...maxes) : -1;
    return tell('fresh', {
      username: nameIn(login),
      rules: said('passwordrules').slice(0, LONGEST),
      pattern: rulesOfPattern(said('pattern'), min, max),
      min,
      max,
      ...boundsOf(input),
    });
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
    entered(target, role);
  }, true]);

  // A press in the field the user is in brings the list back.
  apply(listen, window, ['mousedown', (event) => {
    if (!event.isTrusted || event.target !== focused) return;
    const role = roleOf(focused);
    if (role) entered(focused, role);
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

  // The user signs in, up, or changes a password: what is in the fields is
  // told as they send it, and what became of it after. The browser keeps it
  // until it knows, and offers to save what the site took alone.
  //
  // Sending is a form sent, or a button pressed or Enter in a form a script
  // sends. Taken is, as Chrome has it, the form gone from the page, or
  // another document in its place without the form (the browser tells
  // that, from what the next document says in `forms`). Refused is the same
  // form asking again, or the user typing another password in it.
  let sent = null;
  const WATCHED = 250;
  const WATCH_FOR = 30000;

  const isRefusal = () =>
    [...apply(allIn, doc, [
      '[aria-invalid=true], [role=alert], [class*=error i], [class*=invalid i], [id*=error i]',
    ])].slice(0, 200).some((element) =>
      shown(element) && (attributeOf(element, 'aria-invalid') === 'true' || short(apply(textOf, element, []), 20) !== ''));

  // The forms with a password that show, and what each does.
  const formsShown = () => {
    const seen = [];
    for (const input of apply(allIn, doc, ['input'])) {
      if (seen.length >= 8) break;
      if (!shown(input) || !(typeOf(input) === 'password' || masked.has(input))) continue;
      const login = formWith(input);
      if (login.kind === '' || login.kind === 'name') continue;
      if (seen.some((other) => other.login.form === login.form)) continue;
      const main = login.fresh || login.current;
      seen.push({ login, kind: login.kind, empty: valueOf(main) === '' });
    }
    return seen;
  };

  const settle = (taken) => {
    if (!sent) return;
    stop(sent.watch);
    sent = null;
    tell('settled', { taken });
  };

  const watch = () => {
    if (!sent) return;
    sent.watched += WATCHED;
    if (sent.watched > WATCH_FOR) {
      stop(sent.watch);
      return;
    }
    const again = formsShown().find((form) => form.kind === sent.kind);
    // A form to change a password may stay, and is emptied once it did.
    // One to sign in that is emptied asks again.
    const changed = again && sent.kind === 'change' && again.empty && !isRefusal();
    // It is gone when it is still gone a moment later: some pages take the
    // form away while they wait, and put it back with an error.
    sent.gone = !again || changed ? sent.gone + 1 : 0;
    if (sent.gone >= 4) return settle(true);
    // An error beside the form that is still there: refused, or the next
    // page the user goes to would pass for the site taking it. One that was
    // there before may be of the time before, and is given time to go.
    sent.refused = again && !changed && isRefusal() ? sent.refused + 1 : 0;
    if (sent.refused >= (sent.erred ? 20 : 3)) settle(false);
    return undefined;
  };

  const sending = (field) => {
    const login = formWith(field);
    // The browser holds back a form with a field that is not as it asks.
    if (login.form && !apply(hasAttribute, login.form, ['novalidate'])
      && apply(matches, login.form, [':invalid'])) return;
    const username = nameIn(login);
    if (login.kind === 'name') {
      if (username) tell('name', { username });
      return;
    }
    const main = login.fresh || login.current;
    if (!main) return;
    const password = valueOf(main).slice(0, LONGEST);
    // Two that differ are refused by the page, or by the site.
    if (!password || (login.confirm && valueOf(login.confirm) !== valueOf(main))) return;
    const current = login.fresh && login.current ? valueOf(login.current).slice(0, LONGEST) : '';
    if (sent) stop(sent.watch);
    sent = { kind: login.kind, watched: 0, gone: 0, refused: 0, erred: isRefusal(), watch: every(watch, WATCHED) };
    tell('submit', { username, password, current, kind: login.kind });
  };

  apply(listen, window, ['submit', (event) => {
    if (!event.isTrusted) return;
    const inputs = [...apply(formElements, event.target, [])].filter((field) => isInput(field) && shown(field));
    const field = inputs.find((input) => isPassword(described(input))) || inputs[0];
    if (field) sending(field);
  }, true]);

  // A button that does something else than send: one that shows the
  // password, takes the user back, or signs in through another site.
  const NOT_SENDING = /show|hide|reveal|toggle|forgot|cancel|back|close|clear|help|resend|copy|generate|google|apple|facebook|microsoft|github|passkey|sso|afficher|masquer|anzeigen|abbrechen|annuler/i;
  apply(listen, window, ['click', (event) => {
    if (!event.isTrusted) return;
    const button = apply(closest, event.target, ['button, input[type=submit], input[type=button], [role=button]']);
    if (!button) return;
    const called = ['aria-label', 'id', 'name', 'class', 'title'].map((name) => attributeOf(button, name)).join(' ');
    const said = `${called} ${short(isInput(button) ? valueOf(button) : apply(textOf, button, []), 60)}`;
    if (attributeOf(button, 'type') !== 'submit' && NOT_SENDING.test(said)) return;
    const form = apply(closest, button, ['form']);
    const inputs = (form ? [...apply(formElements, form, [])] : [...apply(allIn, doc, ['input'])])
      .filter((input) => isInput(input) && shown(input));
    const field = inputs.includes(focused) ? focused : inputs.find((input) => isPassword(described(input)));
    if (field || inputs[0]) sending(field || inputs[0]);
  }, true]);
  apply(listen, window, ['keydown', (event) => {
    if (event.isTrusted && event.key === 'Enter' && isInput(event.target) && roleOf(event.target)) {
      sending(event.target);
    }
  }, true]);

  apply(listen, window, ['input', (event) => {
    if (!event.isTrusted || !isInput(event.target)) return;
    const input = event.target;
    // The user changes the strong password in its field: the one that asks
    // for it again follows, as in Chrome, and the browser keeps what it is.
    if (strong && input === strong.fresh) {
      const value = valueOf(input);
      const follows = strong.confirm && apply(connected, strong.confirm, []) && valueOf(strong.confirm) === strong.value;
      strong.value = value;
      if (follows) write(strong.confirm, value);
      if (value === '') strong = null;
      entered(input, 'new');
      return;
    }
    // The user types: the list would be over the field that follows.
    if (input === focused && typeOf(input) === 'password' && roleOf(input) === 'new') tell('leave', {});
    // Another password typed after one was sent: that one was refused.
    if (sent && typeOf(input) === 'password') settle(false);
  }, true]);

  // What this document asks, once it is there: the browser waits for it to
  // know whether the document before it signed the user in. One that sent
  // a login since says nothing: it would speak against itself.
  apply(listen, window, ['load', () => {
    later(() => {
      if (sent) return;
      const forms = formsShown();
      tell('forms', {
        status: status(),
        kinds: forms.map((form) => form.kind),
        refused: forms.length > 0 && isRefusal(),
      });
    }, 800);
  }, { once: true }]);

  // Writes `value` in `input` as typing would: the page's scripts, and the
  // frameworks that keep what a field holds, hear it.
  const write = (input, value) => {
    apply(inputValue.set, input, [value]);
    apply(dispatch, input, [new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertReplacementText' })]);
    apply(dispatch, input, [new PlainEvent('change', { bubbles: true })]);
  };
  // The name a page has settled already is left as it is.
  const isOpen = (input) => !apply(inputDisabled, input, []) && !apply(inputReadOnly, input, []);

  return {
    // Fills the form the user was last in with what the browser gives,
    // when this document is still of the origin it was chosen for. `kind`
    // says what: '' for a login, its name and its current password; `code`
    // for a one-time code, given as the password; `strong` for a new
    // password, written where it is asked for again too.
    fill(username, password, origin, kind) {
      if (window.location.origin !== origin) return false;
      const field = focused && apply(connected, focused, []) ? focused : doc.activeElement;
      if (!isInput(field) || !apply(contains, doc, [field])) return false;
      if (kind === 'code') {
        const boxes = boxesOf(field);
        if (!boxes) return false;
        if (boxes.length === 1) {
          write(field, password);
        } else {
          boxes.slice(0, password.length).forEach((box, at) => write(box, password[at]));
        }
        return true;
      }
      const login = formWith(field);
      if (kind === 'strong') {
        if (!login.fresh) return false;
        strong = { fresh: login.fresh, confirm: login.confirm, value: password };
        write(login.fresh, password);
        if (login.confirm) write(login.confirm, password);
        return true;
      }
      if (login.kind === '' || login.kind === 'signup') return false;
      if (login.username && username && isOpen(login.username)) write(login.username, username);
      if (login.current && password) write(login.current, password);
      return true;
    },
  };
}
