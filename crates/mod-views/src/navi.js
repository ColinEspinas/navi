// The module a mod's view imports from, as "navi": the class it extends,
// and the parts it is drawn with. Each part is one of fndn's components,
// named for what it is; the browser draws it, in its own colours and sizes.
//
// A part is checked where it is made: a prop that is not one of its own, or
// a value of the wrong kind, throws there, so that the problem names the
// line of the mod that wrote it. The browser checks the tree it is given
// once more, without trusting this module.
//
// What the browser lends is `globalThis.__navi`, taken away as this module
// is read: the view reaches it only through `cx`.

const host = globalThis.__navi;
delete globalThis.__navi;
// A view runs no text as code.
delete globalThis.eval;

/** The class a view extends. */
export class View {}

// The most parts a tree holds, and how deep it goes: a view is a block of
// the sidebar, not a page.
const MOST_PARTS = 400;
const DEEPEST = 12;
// The longest text a part shows.
const LONGEST_TEXT = 500;
// The shortest time between two runs of a timer, in milliseconds, and the
// most timers a view keeps.
const SHORTEST_TIMER = 250;
const MOST_TIMERS = 16;

const made = new WeakSet();

function fail(part, message) {
  throw new TypeError(`${part}: ${message}`);
}

function described(value) {
  if (value === null) return "null";
  if (Array.isArray(value)) return "an array";
  return typeof value === "object" ? "an object" : `${typeof value} ${JSON.stringify(value)}`;
}

// What each prop may be, and the words that say it.
const kinds = {
  text: [(value) => typeof value === "string", "a string"],
  flag: [(value) => typeof value === "boolean", "true or false"],
  handler: [(value) => typeof value === "function", "a function"],
  gap: [(value) => [0, 1, 2, 3, 4].includes(value), "0, 1, 2, 3 or 4"],
  value: [(value) => typeof value === "number" && value >= 0 && value <= 1, "a number from 0 to 1"],
  detail: [
    (value) => typeof value === "string" || Number.isInteger(value),
    "a string, or a whole number",
  ],
  icon: [(value) => typeof value === "string" && host.knowsIcon(value), "the name of one of fndn's icons, as \"clock\""],
};

function oneOf(...words) {
  return [(value) => words.includes(value), words.map((word) => `"${word}"`).join(", ")];
}

function checked(part, given, allowed) {
  const props = {};
  if (given === undefined || given === null) return props;
  if (typeof given !== "object" || Array.isArray(given) || made.has(given)) {
    fail(part, `its props are an object, not ${described(given)}`);
  }
  for (const [key, value] of Object.entries(given)) {
    const kind = allowed[key];
    if (kind === undefined) {
      fail(part, `there is no prop "${key}": ${part} takes ${Object.keys(allowed).join(", ")}`);
    }
    if (value === undefined) continue;
    const [fits, words] = kind;
    if (!fits(value)) fail(part, `"${key}" is ${words}, not ${described(value)}`);
    if (typeof value === "string" && value.length > LONGEST_TEXT) {
      fail(part, `"${key}" is longer than ${LONGEST_TEXT} characters`);
    }
    props[key] = value;
  }
  return props;
}

function words(part, text, name) {
  if (typeof text !== "string") fail(part, `${name} is a string, not ${described(text)}`);
  if (text.length > LONGEST_TEXT) fail(part, `${name} is longer than ${LONGEST_TEXT} characters`);
  return text;
}

function node(fields) {
  const part = Object.freeze(fields);
  made.add(part);
  return part;
}

// The parts a layout holds: parts, or strings, which are text. What is
// null, undefined or false is left out, so that `shown && item(...)` reads
// as it means; arrays are laid flat, so that `tabs.map(...)` can be given.
function children(part, given) {
  const out = [];
  const take = (child) => {
    if (child === null || child === undefined || child === false) return;
    if (Array.isArray(child)) return child.forEach(take);
    if (typeof child === "string") return out.push(text(child));
    if (!made.has(child)) fail(part, `holds parts made by navi's functions, or strings, not ${described(child)}`);
    out.push(child);
  };
  given.forEach(take);
  return out;
}

// A layout takes its props first, or none and its parts at once.
function layout(part, allowed, args) {
  const [first, ...rest] = args;
  const isProps = first !== null && typeof first === "object" && !Array.isArray(first) && !made.has(first);
  const props = checked(part, isProps ? first : undefined, allowed);
  return [props, children(part, isProps ? rest : args)];
}

/** Parts one under the other. */
export function stack(...args) {
  const [props, parts] = layout("stack", { gap: kinds.gap }, args);
  return node({ kind: "stack", gap: props.gap ?? 1, children: parts });
}

/** Parts side by side, in the middle of the row's height. */
export function row(...args) {
  const [props, parts] = layout("row", { gap: kinds.gap, justify: oneOf("start", "between", "end") }, args);
  return node({ kind: "row", gap: props.gap ?? 2, justify: props.justify ?? "start", children: parts });
}

/** A line of text. */
export function text(content, props) {
  const given = checked("text", props, {
    tone: oneOf("default", "muted", "faint"),
    size: oneOf("sm", "xs"),
    weight: oneOf("regular", "medium"),
  });
  return node({
    kind: "text",
    text: words("text", content, "its text"),
    tone: given.tone ?? "default",
    size: given.size ?? "sm",
    weight: given.weight ?? "regular",
  });
}

/** A row of the sidebar, as a tab's: a glyph, a label, and what follows. */
export function item(props) {
  const given = checked("item", props, {
    icon: kinds.icon,
    label: kinds.text,
    detail: kinds.detail,
    active: kinds.flag,
    onClick: kinds.handler,
  });
  if (given.label === undefined) fail("item", "it needs a label");
  return node({
    kind: "item",
    icon: given.icon ?? null,
    label: given.label,
    detail: given.detail ?? null,
    active: given.active ?? false,
    onClick: given.onClick ?? null,
  });
}

/** A button: a label, an icon, or both. */
export function button(props) {
  const given = checked("button", props, {
    label: kinds.text,
    icon: kinds.icon,
    variant: oneOf("outline", "ghost", "secondary"),
    size: oneOf("xs", "sm"),
    onClick: kinds.handler,
  });
  if (given.label === undefined && given.icon === undefined) fail("button", "it needs a label, an icon, or both");
  return node({
    kind: "button",
    label: given.label ?? null,
    icon: given.icon ?? null,
    variant: given.variant ?? "outline",
    size: given.size ?? "sm",
    onClick: given.onClick ?? null,
  });
}

/** A switch, with what it turns on and off beside it. (`switch` is a word
 * of JavaScript's own: no function can take it as its name.) */
export function setting(props) {
  const given = checked("setting", props, { label: kinds.text, on: kinds.flag, onChange: kinds.handler });
  if (given.label === undefined) fail("setting", "it needs a label");
  return node({
    kind: "switch",
    label: given.label,
    on: given.on ?? false,
    onChange: given.onChange ?? null,
  });
}

/** One of fndn's icons, by its name. */
export function icon(name) {
  if (!kinds.icon[0](name)) fail("icon", `${described(name)} is not ${kinds.icon[1]}`);
  return node({ kind: "icon", name });
}

/** Keys to press, as "Ctrl+T". */
export function kbd(keys) {
  return node({ kind: "kbd", keys: words("kbd", keys, "its keys") });
}

/** A number, as a badge. */
export function count(value) {
  if (!Number.isInteger(value)) fail("count", `it counts whole numbers, not ${described(value)}`);
  return node({ kind: "count", value });
}

/** A hairline between parts. */
export function divider() {
  return node({ kind: "divider" });
}

/** How far something has come, from 0 to 1, or a sweep when that is not known. */
export function progress(props) {
  const given = checked("progress", props, { value: kinds.value });
  return node({ kind: "progress", value: given.value ?? null });
}

/** What shows where there is nothing to show. */
export function empty(props) {
  const given = checked("empty", props, { title: kinds.text, hint: kinds.text, icon: kinds.icon });
  if (given.title === undefined) fail("empty", "it needs a title");
  return node({ kind: "empty", title: given.title, hint: given.hint ?? null, icon: given.icon ?? null });
}

// The running view: what the browser calls, never the mod.

let view = null;
let cx = null;
// The functions of the tree last drawn, by the number the browser knows them by.
let handlers = [];
const timers = new Map();
let lastTimer = 0;
// What runs the mod's commands, once the view listens for them.
let commandHandler = null;

function context() {
  return Object.freeze({
    notify() {
      host.notify();
    },
    tabs() {
      return JSON.parse(host.tabs());
    },
    spaces() {
      return JSON.parse(host.spaces());
    },
    run(command) {
      host.run(words("cx.run", command, "the command"));
    },
    open(address) {
      host.open(words("cx.open", address, "the address"));
    },
    onCommand(run) {
      if (typeof run !== "function") fail("cx.onCommand", `it is given a function, not ${described(run)}`);
      commandHandler = run;
      host.listen();
    },
    log(...parts) {
      host.log(parts.map((part) => (typeof part === "string" ? part : JSON.stringify(part))).join(" "));
    },
    store: Object.freeze({
      get(key) {
        const kept = host.storeGet(words("cx.store.get", key, "the key"));
        return kept === undefined ? undefined : JSON.parse(kept);
      },
      set(key, value) {
        words("cx.store.set", key, "the key");
        host.storeSet(key, value === undefined ? undefined : JSON.stringify(value));
      },
    }),
    timer: Object.freeze({
      every(milliseconds, run) {
        if (typeof milliseconds !== "number" || !(milliseconds >= SHORTEST_TIMER)) {
          fail("cx.timer.every", `it runs at most every ${SHORTEST_TIMER} milliseconds, not ${described(milliseconds)}`);
        }
        if (typeof run !== "function") fail("cx.timer.every", `it runs a function, not ${described(run)}`);
        if (timers.size >= MOST_TIMERS) fail("cx.timer.every", `a view keeps at most ${MOST_TIMERS} timers`);
        const id = ++lastTimer;
        timers.set(id, run);
        host.timer(id, Math.round(milliseconds));
        return id;
      },
      stop(id) {
        if (timers.delete(id)) host.stopTimer(id);
      },
    }),
  });
}

// The tree as the browser reads it: plain data, each function in it
// replaced by its number.
function plain(part, depth, counted) {
  if (++counted.parts > MOST_PARTS) throw new RangeError(`a view shows at most ${MOST_PARTS} parts`);
  if (depth > DEEPEST) throw new RangeError(`a view's parts go at most ${DEEPEST} deep`);
  const out = {};
  for (const [key, value] of Object.entries(part)) {
    if (typeof value === "function") {
      handlers.push(value);
      out[key] = handlers.length - 1;
    } else if (key === "children") {
      out.children = value.map((child) => plain(child, depth + 1, counted));
    } else {
      out[key] = value;
    }
  }
  return out;
}

export const __runtime = Object.freeze({
  start(Class, props) {
    if (typeof Class !== "function" || !(Class.prototype instanceof View)) {
      throw new TypeError('the script\'s default export is a class that extends View, imported from "navi"');
    }
    view = new Class();
    if (typeof view.render !== "function") throw new TypeError("the view has no render(cx)");
    cx = context();
    if (typeof view.init === "function") view.init(JSON.parse(props), cx);
  },
  render() {
    handlers = [];
    const tree = view.render(cx);
    if (tree === null || tree === undefined || tree === false) return "null";
    if (!made.has(tree)) {
      throw new TypeError(`render(cx) returns a part made by navi's functions, as stack(...), not ${described(tree)}`);
    }
    return JSON.stringify(plain(tree, 0, { parts: 0 }));
  },
  dispatch(handler, value) {
    const run = handlers[handler];
    if (run !== undefined) run(value);
  },
  fire(timer) {
    const run = timers.get(timer);
    if (run !== undefined) run();
  },
  command(id, args) {
    if (commandHandler !== null) commandHandler(id, JSON.parse(args));
  },
});
