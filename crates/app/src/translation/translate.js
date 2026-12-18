// Translation, in the page: its text is cut into units, each sent to the
// browser as it comes into view, and put back translated in place, keeping
// the page's own elements, links and listeners. New text the page adds is
// translated as it appears. Showing the original puts every unit back as it
// was.
//
// A function of the pair of languages. It keeps a translator under a symbol
// of the global registry, whose `next()` is a promise of the next units to
// translate (`{ units: [{ id, text, html }] }`, or `{ stopped: true }`
// once it stopped), `apply(results)` puts back what they became
// (`[{ id, text }]`), and `stop()` shows the page as it was. Nothing leaves
// the page but through `next()`, which the browser alone calls.
({ from, to }) => {
  const KEY = Symbol.for('navi.translate');
  const running = globalThis[KEY];
  if (running && !running.stopped) {
    if (running.from === from && running.to === to) return { started: false };
    running.stop();
  }

  // What is never translated: code, what the user types, what is drawn, and
  // what the page says is not to be.
  const SKIPPED = new Set([
    'SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'CODE', 'PRE', 'KBD', 'SAMP',
    'TEXTAREA', 'INPUT', 'SELECT', 'OPTION', 'SVG', 'MATH', 'CANVAS', 'IFRAME',
    'VIDEO', 'AUDIO', 'OBJECT', 'EMBED', 'IMG', 'PICTURE', 'BR', 'HR', 'WBR',
  ]);
  // Elements that sit inside a line of text: a unit holds them, and they
  // keep their place in its translation.
  const INLINE = new Set([
    'A', 'ABBR', 'B', 'BDI', 'BDO', 'CITE', 'DATA', 'DFN', 'EM', 'I', 'MARK',
    'Q', 'S', 'SMALL', 'SPAN', 'STRONG', 'SUB', 'SUP', 'TIME', 'U', 'VAR',
    'FONT', 'LABEL', 'DEL', 'INS', 'RUBY', 'RT', 'RP', 'BIG', 'TT', 'STRIKE',
    'CODE', 'KBD', 'SAMP', 'IMG', 'BR', 'WBR', 'PICTURE', 'SVG', 'MATH',
  ]);
  // How many units, and how much text, go to the browser at once.
  const BATCH_UNITS = 24;
  const BATCH_TEXT = 3000;
  // How long new text the page adds waits, so that a burst of changes is
  // looked at once.
  const SETTLE = 400;

  const translator = {
    from,
    to,
    stopped: false,
    // Each unit: { id, kind: 'element' | 'text', node, original, done }.
    units: new Map(),
    unitOf: new WeakMap(),
    // The units each element watched for coming into view holds.
    holders: new Map(),
    lastId: 0,
    queue: [],
    waiting: null,
    // Each element changed: the children it had.
    originals: new Map(),
    // What each text became, for the page's life: the same text again is
    // not sent again.
    known: new Map(),
    applying: false,
  };

  const skipped = (element) =>
    SKIPPED.has(element.tagName.toUpperCase()) ||
    element.getAttribute('translate') === 'no' ||
    element.classList.contains('notranslate') ||
    element.isContentEditable;

  // Whether the element is part of a line, as its tag says.
  const inline = (element) => INLINE.has(element.tagName.toUpperCase());

  // Whether a unit, or text already given to the browser, holds the node.
  const claimed = (node) => {
    for (let at = node; at; at = at.parentNode) {
      if (translator.unitOf.has(at)) return true;
    }
    return false;
  };

  const hasText = (node) => /\S/.test(node.textContent || '') && /[\p{L}]/u.test(node.textContent || '');

  // An element is a unit when it holds text of its own and all it holds is
  // part of a line: a paragraph, a heading, a link in a menu.
  const isBlock = (element) => {
    let ownText = false;
    for (const child of element.childNodes) {
      if (child.nodeType === Node.TEXT_NODE) {
        if (/\S/.test(child.data)) ownText = true;
      } else if (child.nodeType === Node.ELEMENT_NODE) {
        if (!inline(child) && !skipped(child)) return false;
      }
    }
    return ownText || hasText(element);
  };

  const addUnit = (kind, node) => {
    if (claimed(node)) return;
    const id = ++translator.lastId;
    const unit = { id, kind, node, done: false, sent: false };
    translator.units.set(id, unit);
    translator.unitOf.set(node, unit);
    const holder = kind === 'text' ? node.parentElement : node;
    const held = translator.holders.get(holder);
    if (held) held.push(unit);
    else translator.holders.set(holder, [unit]);
    watcher.observe(holder);
  };

  // Finds the units under `root`.
  const collect = (root) => {
    if (root.nodeType === Node.TEXT_NODE) {
      if (hasText(root) && root.parentElement && !skipped(root.parentElement)) {
        const parent = root.parentElement;
        if (inline(parent) || isBlock(parent)) collect(parent);
        else addUnit('text', root);
      }
      return;
    }
    if (root.nodeType !== Node.ELEMENT_NODE || skipped(root) || !hasText(root)) return;
    if (root !== document.body && isBlock(root)) {
      // A line inside a line is its line's: the unit is the outer block.
      let block = root;
      while (
        block.parentElement &&
        block.parentElement !== document.body &&
        inline(block) &&
        isBlock(block.parentElement) &&
        !skipped(block.parentElement)
      ) {
        block = block.parentElement;
      }
      addUnit('element', block);
      return;
    }
    for (const child of root.childNodes) {
      if (child.nodeType === Node.TEXT_NODE) {
        if (hasText(child)) addUnit('text', child);
      } else {
        collect(child);
      }
    }
  };

  const escape = (text) =>
    text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

  // The unit's text as the engine takes it: for an element, its markup with
  // each element inside named by a number and nothing else of it.
  const serialize = (unit) => {
    if (unit.kind === 'text') return { text: unit.node.data, html: false, parts: null };
    const parts = [];
    const write = (element) => {
      let html = '';
      for (const child of element.childNodes) {
        if (child.nodeType === Node.TEXT_NODE) {
          html += escape(child.data);
        } else if (child.nodeType === Node.ELEMENT_NODE) {
          const at = parts.push(child) - 1;
          const tag = child.tagName.toLowerCase().replace(/[^a-z0-9-]/g, '') || 'span';
          html += skipped(child)
            ? `<${tag} data-n="${at}"></${tag}>`
            : `<${tag} data-n="${at}">${write(child)}</${tag}>`;
        }
      }
      return html;
    };
    return { text: write(unit.node), html: true, parts };
  };

  // Puts the children of `element` as `translated` says, in the elements it
  // had: `parts` are those elements by their number.
  const rebuild = (element, translated, parts, used) => {
    const children = [];
    for (const child of translated.childNodes) {
      if (child.nodeType === Node.TEXT_NODE) {
        children.push(document.createTextNode(child.data));
      } else if (child.nodeType === Node.ELEMENT_NODE) {
        const part = parts[Number(child.getAttribute('data-n'))];
        if (part && !used.has(part)) {
          used.add(part);
          if (!skipped(part)) rebuild(part, child, parts, used);
          children.push(part);
        } else {
          // An element the translation has twice, or made up: its text alone.
          children.push(document.createTextNode(child.textContent));
        }
      }
    }
    if (!translator.originals.has(element)) {
      translator.originals.set(element, Array.from(element.childNodes));
    }
    element.replaceChildren(...children);
  };

  const put = (unit, result) => {
    if (unit.kind === 'text') {
      if (!translator.originals.has(unit.node)) translator.originals.set(unit.node, unit.node.data);
      const [, before, , after] = unit.node.data.match(/^(\s*)([\s\S]*?)(\s*)$/);
      unit.node.data = before + result.trim() + after;
      return;
    }
    const template = document.createElement('template');
    template.innerHTML = result;
    const used = new Set();
    rebuild(unit.node, template.content, unit.parts, used);
    // An element the translation lost keeps its place at the end.
    for (const part of unit.parts) {
      if (!used.has(part) && part.parentNode === null) {
        unit.node.appendChild(part);
      }
    }
  };

  const send = () => {
    if (!translator.waiting || translator.queue.length === 0) return;
    const units = [];
    let length = 0;
    while (translator.queue.length && units.length < BATCH_UNITS && length < BATCH_TEXT) {
      const unit = translator.queue.shift();
      if (unit.done || unit.sent || !translator.units.has(unit.id)) continue;
      const { text, html, parts } = serialize(unit);
      unit.parts = parts;
      unit.source = text;
      const known = translator.known.get(text);
      if (known !== undefined) {
        applyOne(unit, known);
        continue;
      }
      unit.sent = true;
      units.push({ id: unit.id, text, html });
      length += text.length;
    }
    if (units.length === 0) {
      if (translator.queue.length) send();
      return;
    }
    const resolve = translator.waiting;
    translator.waiting = null;
    resolve({ units });
  };

  const applyOne = (unit, text) => {
    translator.applying = true;
    try {
      put(unit, text);
    } catch (_) {
      // A unit the page took apart meanwhile stays as it is.
    }
    unit.done = true;
    // What changed here is not new text of the page's.
    mutations.takeRecords();
    translator.applying = false;
  };

  // Units come into view, or close to it: they are queued, the nearest
  // first.
  const watcher = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        watcher.unobserve(entry.target);
        for (const unit of translator.holders.get(entry.target) || []) {
          if (!unit.done && !unit.sent) translator.queue.push(unit);
        }
        translator.holders.delete(entry.target);
      }
      send();
    },
    { rootMargin: '50% 0px 100% 0px' },
  );

  // Text the page adds or changes, once it settles.
  let changed = new Set();
  let settling = null;
  const mutations = new MutationObserver((records) => {
    if (translator.applying || translator.stopped) return;
    for (const record of records) {
      if (record.type === 'characterData') {
        const unit = unitAround(record.target);
        if (unit) forgetUnit(unit);
        changed.add(record.target);
      } else {
        const unit = unitAround(record.target);
        if (unit && unit.done) forgetUnit(unit);
        for (const node of record.addedNodes) changed.add(node);
        if (unit) changed.add(unit.node);
      }
    }
    if (!settling) {
      settling = setTimeout(() => {
        settling = null;
        const nodes = changed;
        changed = new Set();
        for (const node of nodes) if (node.isConnected) collect(node);
        send();
      }, SETTLE);
    }
  });

  const unitAround = (node) => {
    for (let at = node; at; at = at.parentNode) {
      const unit = translator.unitOf.get(at);
      if (unit) return unit;
    }
    return null;
  };

  // A unit whose text the page changed: what is there now is its text.
  const forgetUnit = (unit) => {
    translator.units.delete(unit.id);
    translator.unitOf.delete(unit.node);
    translator.originals.delete(unit.node);
  };

  translator.next = () =>
    new Promise((resolve) => {
      if (translator.stopped) return resolve({ stopped: true });
      if (translator.waiting) translator.waiting({ units: [] });
      translator.waiting = resolve;
      send();
    });

  translator.apply = (results) => {
    for (const { id, text } of results || []) {
      const unit = translator.units.get(id);
      if (!unit || unit.done || typeof text !== 'string') continue;
      if (unit.source !== undefined) translator.known.set(unit.source, text);
      applyOne(unit, text);
    }
    return { done: true };
  };

  translator.stop = () => {
    if (translator.stopped) return { stopped: true };
    translator.stopped = true;
    watcher.disconnect();
    mutations.disconnect();
    clearTimeout(settling);
    translator.applying = true;
    for (const [node, original] of translator.originals) {
      try {
        if (node.nodeType === Node.TEXT_NODE) node.data = original;
        else node.replaceChildren(...original);
      } catch (_) {
        // A node the page took apart meanwhile.
      }
    }
    translator.applying = false;
    translator.originals.clear();
    if (translator.waiting) {
      translator.waiting({ stopped: true });
      translator.waiting = null;
    }
    return { stopped: true };
  };

  if (document.body) collect(document.body);
  if (document.title) {
    // The title is a unit of its own, out of view but read in the tab.
    const title = document.querySelector('head > title');
    if (title && title.firstChild && title.firstChild.nodeType === Node.TEXT_NODE) {
      const id = ++translator.lastId;
      const unit = { id, kind: 'text', node: title.firstChild, done: false, sent: false };
      translator.units.set(id, unit);
      translator.unitOf.set(unit.node, unit);
      translator.queue.push(unit);
    }
  }
  mutations.observe(document.documentElement, {
    childList: true,
    subtree: true,
    characterData: true,
  });
  globalThis[KEY] = translator;
  return { started: true, units: translator.units.size };
}
