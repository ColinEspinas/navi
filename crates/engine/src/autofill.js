// Hears the forms of a document that may ask for an address or a card, and
// fills one when the browser asks.
//
// This runs in each document of the web, in each frame, as the document's
// context is made: before any script of the page. It is a function given
// `report`, the engine's way to tell the browser, and it keeps `report` to
// itself: no script of the page can reach it. What it tells is only ever
// heard as the word of the frame it runs in (see `logins.js`, which runs
// beside it the same way).
//
// It describes the fields of the form the user went into: their kind,
// their `autocomplete` attribute, name, id, label and placeholder, never
// what is in them. The browser reads what each asks for. What is in them
// is told only once the user sends the form, for the browser to offer to
// save the address or the card in it. It tells what the user does, and
// nothing a script of the page does (`isTrusted`).
(report) => {
  'use strict';
  const apply = Reflect.apply;
  const getter = (prototype, name) => Object.getOwnPropertyDescriptor(prototype, name).get;
  const listen = EventTarget.prototype.addEventListener;
  const dispatch = EventTarget.prototype.dispatchEvent;
  const stringify = JSON.stringify;
  const parse = JSON.parse;
  const rectOf = Element.prototype.getBoundingClientRect;
  const closest = Element.prototype.closest;
  const attribute = Element.prototype.getAttribute;
  const byId = Document.prototype.getElementById;
  const contains = Node.prototype.contains;
  const connected = getter(Node.prototype, 'isConnected');
  const textOf = getter(Node.prototype, 'textContent');
  const inputValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value');
  const areaValue = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value');
  const listValue = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value');
  const inputType = getter(HTMLInputElement.prototype, 'type');
  const inputLabels = getter(HTMLInputElement.prototype, 'labels');
  const areaLabels = getter(HTMLTextAreaElement.prototype, 'labels');
  const listLabels = getter(HTMLSelectElement.prototype, 'labels');
  const inputForm = getter(HTMLInputElement.prototype, 'form');
  const areaForm = getter(HTMLTextAreaElement.prototype, 'form');
  const listForm = getter(HTMLSelectElement.prototype, 'form');
  const listOptions = getter(HTMLSelectElement.prototype, 'options');
  const optionText = getter(HTMLOptionElement.prototype, 'text');
  const optionValue = getter(HTMLOptionElement.prototype, 'value');
  const selectedIndex = getter(HTMLSelectElement.prototype, 'selectedIndex');
  const formElements = getter(HTMLFormElement.prototype, 'elements');
  const allIn = Document.prototype.querySelectorAll;
  const allUnder = Element.prototype.querySelectorAll;
  const activation = navigator.userActivation;
  const isActive = activation ? getter(UserActivation.prototype, 'isActive') : null;
  const later = window.setTimeout;
  const InputEvent = window.InputEvent;
  const PlainEvent = window.Event;
  const Input = window.HTMLInputElement;
  const Area = window.HTMLTextAreaElement;
  const List = window.HTMLSelectElement;
  const doc = document;

  // The kinds of `<input>` an address or a card is typed in.
  const TYPED = ['text', 'email', 'tel', 'number', 'search', ''];
  // The most fields of a form described, and the longest text of each.
  const MOST_FIELDS = 150;
  const LONGEST = 200;

  const tell = (kind, what) => {
    try {
      report(kind, stringify(what));
    } catch (_) {
      // The browser hears nothing, and the page goes on.
    }
  };

  const typeOf = (input) => apply(inputType, input, []);
  const kindOf = (field) => {
    if (field instanceof Input) return typeOf(field);
    if (field instanceof List) return 'select';
    if (field instanceof Area) return 'textarea';
    return null;
  };
  const isField = (node) =>
    (node instanceof Input && TYPED.includes(typeOf(node))) || node instanceof List || node instanceof Area;
  const shown = (element) => {
    if (!apply(connected, element, [])) return false;
    const rect = apply(rectOf, element, []);
    return rect.width > 0 && rect.height > 0;
  };
  // A list a page draws its own way over is often hidden: it is filled all
  // the same, and the page's own list follows it.
  const counts = (field) => isField(field) && (field instanceof List || shown(field));
  const short = (text) => String(text || '').replace(/\s+/g, ' ').trim().slice(0, LONGEST);
  const read = (field, name) => short(apply(attribute, field, [name]));

  const formOf = (field) => {
    if (field instanceof Input) return apply(inputForm, field, []);
    if (field instanceof Area) return apply(areaForm, field, []);
    if (field instanceof List) return apply(listForm, field, []);
    return null;
  };

  // The fields that go with `field`: those of its form, or of the document
  // when it is in none, in the order of the document.
  const fieldsWith = (field) => {
    const form = formOf(field);
    const all = form
      ? [...apply(formElements, form, [])]
      : [...apply(allIn, doc, ['input, select, textarea'])];
    return all.filter(counts).slice(0, MOST_FIELDS);
  };

  const labelOf = (field) => {
    const labels = field instanceof Input ? apply(inputLabels, field, [])
      : field instanceof Area ? apply(areaLabels, field, [])
        : apply(listLabels, field, []);
    if (labels && labels.length > 0) return short(apply(textOf, labels[0], []));
    const aria = read(field, 'aria-label');
    if (aria) return aria;
    const by = apply(attribute, field, ['aria-labelledby']);
    if (by) {
      const named = apply(byId, doc, [String(by).split(/\s+/)[0]]);
      if (named) return short(apply(textOf, named, []));
    }
    return '';
  };

  const describe = (field) => {
    const longest = field instanceof Input || field instanceof Area ? field.maxLength : -1;
    return {
      kind: kindOf(field),
      autocomplete: read(field, 'autocomplete'),
      name: read(field, 'name'),
      id: read(field, 'id'),
      label: labelOf(field),
      placeholder: read(field, 'placeholder'),
      max_length: longest > 0 && longest < 10000 ? longest : null,
    };
  };

  // What is in `field`: for a list, the text of the option chosen, which
  // reads the same on another site.
  const valueOf = (field) => {
    if (field instanceof List) {
      const at = apply(selectedIndex, field, []);
      const options = apply(listOptions, field, []);
      return at >= 0 && options[at] ? short(apply(optionText, options[at], [])) : '';
    }
    const value = field instanceof Area ? apply(areaValue.get, field, []) : apply(inputValue.get, field, []);
    return String(value).slice(0, LONGEST);
  };

  const boundsOf = (element) => {
    const rect = apply(rectOf, element, []);
    return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
  };

  // The fields of the form the user was last in, as they were described:
  // a fill names them by their place among these.
  let described = [];
  let focused = null;
  // The user typed in the field since they went in: the list went.
  let typed = false;

  const entered = (field) => {
    described = fieldsWith(field);
    const at = described.indexOf(field);
    if (at < 0) return;
    focused = field;
    typed = false;
    tell('focus', { fields: described.map(describe), focused: at, ...boundsOf(field) });
  };

  apply(listen, window, ['focusin', (event) => {
    if (!event.isTrusted || !isField(event.target)) return;
    // Only what the user did brings the list: not a field a page focused
    // by itself as it loaded.
    if (isActive && !apply(isActive, activation, [])) {
      focused = event.target;
      return;
    }
    entered(event.target);
  }, true]);

  // A press in the field the user is in brings the list back.
  apply(listen, window, ['mousedown', (event) => {
    if (event.isTrusted && event.target === focused && isField(focused)) entered(focused);
  }, true]);

  apply(listen, window, ['focusout', (event) => {
    if (event.isTrusted && event.target === focused) tell('leave', {});
  }, true]);

  // What the user types is theirs: the list goes.
  apply(listen, window, ['input', (event) => {
    if (event.isTrusted && event.target === focused && !typed) {
      typed = true;
      tell('leave', {});
    }
  }, true]);

  // The field moves away from where the list was: the list goes.
  const moved = (event) => {
    if (event.isTrusted && focused) tell('leave', {});
  };
  apply(listen, window, ['scroll', moved, true]);
  apply(listen, window, ['resize', moved, true]);

  // What the fields of a form hold as it is sent, once for the same.
  let reported = '';
  const sent = (fields) => {
    const values = fields.map(valueOf);
    if (values.filter((value) => value).length < 2) return;
    const key = stringify(values);
    if (key === reported) return;
    reported = key;
    tell('submit', { fields: fields.map((field, at) => ({ ...describe(field), value: values[at] })) });
  };

  apply(listen, window, ['submit', (event) => {
    if (!event.isTrusted) return;
    const fields = [...apply(allUnder, event.target, ['input, select, textarea'])].filter(counts);
    sent(fields.slice(0, MOST_FIELDS));
  }, true]);

  // Many pages send a form without submitting it: a script sends what was
  // typed when a button is pressed, then the page goes, or the form does.
  // What is in the fields at that moment is kept, and told once the form
  // or the page is gone.
  let pending = null;
  const settle = () => {
    if (!pending) return;
    const { fields, values } = pending;
    if (fields.some(shown)) return;
    pending = null;
    if (values.filter((value) => value).length < 2) return;
    const key = stringify(values);
    if (key === reported) return;
    reported = key;
    tell('submit', { fields: fields.map((field, at) => ({ ...describe(field), value: values[at] })) });
  };
  const maybeSending = (field) => {
    const fields = fieldsWith(field);
    if (fields.length < 2) return;
    pending = { fields, values: fields.map(valueOf) };
    later(settle, 1500);
    later(settle, 4000);
  };
  apply(listen, window, ['click', (event) => {
    if (!event.isTrusted || !focused) return;
    const button = apply(closest, event.target, ['button, input[type=submit], input[type=button], [role=button]']);
    if (!button) return;
    const form = apply(closest, button, ['form']);
    if (!form || apply(contains, form, [focused])) maybeSending(focused);
  }, true]);
  apply(listen, window, ['keydown', (event) => {
    if (event.isTrusted && event.key === 'Enter' && event.target === focused && !(focused instanceof Area)) {
      maybeSending(focused);
    }
  }, true]);
  apply(listen, window, ['pagehide', () => {
    if (!pending) return;
    const { fields, values } = pending;
    pending = null;
    const key = stringify(values);
    if (values.filter((value) => value).length >= 2 && key !== reported) {
      reported = key;
      tell('submit', { fields: fields.map((field, at) => ({ ...describe(field), value: values[at] })) });
    }
  }, true]);

  // Writes `value` in `field` as typing would: the page's scripts, and the
  // frameworks that keep what a field holds, hear it.
  const write = (field, value) => {
    const setter = field instanceof Area ? areaValue.set : inputValue.set;
    apply(setter, field, [value]);
    apply(dispatch, field, [new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertReplacementText' })]);
    apply(dispatch, field, [new PlainEvent('change', { bubbles: true })]);
  };

  // Chooses the option of `list` that reads as one of `values`, the best
  // first: by its value or its text, letter case aside, then as a number
  // (`4` for `04`), then as the start of its text (`04 - April`).
  const choose = (list, values) => {
    const options = [...apply(listOptions, list, [])];
    const plain = (text) => String(text).trim().toLowerCase();
    const number = (text) => (/^\d+$/.test(String(text).trim()) ? Number(text) : NaN);
    const tests = [
      (option, wanted) => plain(apply(optionValue, option, [])) === wanted
        || plain(apply(optionText, option, [])) === wanted,
      (option, wanted) => !Number.isNaN(number(wanted))
        && (number(apply(optionValue, option, [])) === number(wanted)
          || number(apply(optionText, option, [])) === number(wanted)),
      (option, wanted) => wanted.length >= 2 && plain(apply(optionText, option, [])).startsWith(wanted),
    ];
    for (const test of tests) {
      for (const value of values) {
        const wanted = plain(value);
        if (!wanted) continue;
        const found = options.find((option) => test(option, wanted));
        if (found) {
          apply(listValue.set, list, [apply(optionValue, found, [])]);
          apply(dispatch, list, [new PlainEvent('input', { bubbles: true, composed: true })]);
          apply(dispatch, list, [new PlainEvent('change', { bubbles: true })]);
          return;
        }
      }
    }
  };

  return {
    // Fills the fields of the form the user was last in with what the
    // browser gives, by their place, when this document is still of the
    // origin it was chosen for. A field the user already filled is left
    // as it is, but for the one they are in.
    fill(fills, origin) {
      if (window.location.origin !== origin) return false;
      let given;
      try {
        given = parse(fills);
      } catch (_) {
        return false;
      }
      if (!Array.isArray(given)) return false;
      for (const { index, values } of given) {
        const field = described[index];
        if (!field || !apply(connected, field, []) || !Array.isArray(values) || values.length === 0) continue;
        if (field instanceof List) {
          choose(field, values);
        } else if (field === focused || !valueOf(field)) {
          write(field, String(values[0]));
        }
      }
      return true;
    },
  };
}
