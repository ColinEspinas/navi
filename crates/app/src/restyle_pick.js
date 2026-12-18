// The restyle panel's picker, in the page: the part under the pointer is
// outlined, and a click tells the browser which part it was, by the way
// from it up to the top of the document, for the browser to name it with a
// selector (see `browser_core::restyle::selector`). Escape ends picking.
//
// Evaluated as an expression: its value is a promise of the next thing the
// user did, `{ picked: { steps, label } }` or `{ ended: true }`. The picker
// stays between two evaluations, under a symbol of the global registry,
// until it ends.
(() => {
  const KEY = Symbol.for('navi.restyle.picker');
  if (globalThis[KEY]) return globalThis[KEY].next();

  const told = [];
  let waiting = null;
  const tell = (what) => {
    if (waiting) {
      const resolve = waiting;
      waiting = null;
      resolve(what);
    } else {
      told.push(what);
    }
  };

  // Over everything, in a closed shadow root the page's styles do not
  // reach: a layer that takes the pointer, and the outline.
  const host = document.createElement('navi-restyle-picker');
  host.style.cssText =
    'all: initial !important; position: fixed !important; inset: 0 !important; ' +
    'z-index: 2147483647 !important; display: block !important; cursor: crosshair !important;';
  const root = host.attachShadow({ mode: 'closed' });
  root.innerHTML = `<style>
    .layer { position: fixed; inset: 0; cursor: crosshair; }
    .outline { position: fixed; pointer-events: none; box-sizing: border-box; display: none;
      border: 2px solid #2f6fed; border-radius: 4px; background: rgb(47 111 237 / 0.14); }
    .name { position: fixed; pointer-events: none; display: none; max-width: 320px;
      padding: 2px 6px; border-radius: 4px; background: #2f6fed; color: #fff;
      font: 500 11px/16px system-ui, -apple-system, "Segoe UI", sans-serif;
      white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  </style><div class="layer"></div><div class="outline"></div><div class="name"></div>`;
  const layer = root.querySelector('.layer');
  const outline = root.querySelector('.outline');
  const name = root.querySelector('.name');

  let pointed = null;
  let at = null;

  // The part under the point: the outermost drawing for a part of one,
  // never the document itself.
  const partAt = (x, y) => {
    for (let element of document.elementsFromPoint(x, y)) {
      if (element === host || element === document.documentElement || element === document.body) {
        continue;
      }
      while (element instanceof SVGElement && element.ownerSVGElement) {
        element = element.ownerSVGElement;
      }
      return element;
    }
    return null;
  };

  const short = (element) => {
    let said = element.localName;
    if (element.id) said += '#' + element.id;
    for (const name of [...element.classList].slice(0, 2)) said += '.' + name;
    return said;
  };

  const show = () => {
    if (!pointed || !pointed.isConnected) {
      outline.style.display = 'none';
      name.style.display = 'none';
      return;
    }
    const box = pointed.getBoundingClientRect();
    Object.assign(outline.style, {
      display: 'block',
      left: box.left + 'px',
      top: box.top + 'px',
      width: box.width + 'px',
      height: box.height + 'px',
    });
    name.textContent = short(pointed);
    Object.assign(name.style, {
      display: 'block',
      left: Math.max(0, box.left) + 'px',
      top: (box.top >= 20 ? box.top - 20 : box.bottom + 4) + 'px',
    });
  };

  const point = (event) => {
    at = [event.clientX, event.clientY];
    pointed = partAt(event.clientX, event.clientY);
    show();
  };

  const again = () => {
    if (at) pointed = partAt(at[0], at[1]);
    show();
  };

  // What the browser names the part by: the way up from it, each element
  // with its tag, its id, its classes and its place among its siblings.
  const describe = (element) => {
    const steps = [];
    for (let node = element; node && node.nodeType === 1; node = node.parentElement) {
      const tag = node.localName;
      const parent = node.parentElement;
      const same = parent ? [...parent.children].filter((child) => child.localName === tag) : [node];
      let idUnique = false;
      if (node.id) {
        try {
          idUnique = document.querySelectorAll('#' + CSS.escape(node.id)).length === 1;
        } catch (_) {
          idUnique = false;
        }
      }
      steps.push({
        tag,
        id: node.id || '',
        idUnique,
        classes: [...node.classList].slice(0, 12),
        index: same.indexOf(node) + 1,
        ofType: same.length,
        siblings: same
          .filter((child) => child !== node)
          .slice(0, 50)
          .map((child) => [...child.classList].slice(0, 12)),
      });
      if (tag === 'body' || steps.length >= 32) break;
    }
    const text = (element.innerText || element.textContent || '').trim().slice(0, 120);
    const label =
      element.getAttribute('aria-label') ||
      element.getAttribute('alt') ||
      element.getAttribute('title') ||
      text ||
      short(element);
    return { steps, label };
  };

  const pick = (event) => {
    event.preventDefault();
    event.stopPropagation();
    const part = partAt(event.clientX, event.clientY);
    if (part) tell({ picked: describe(part) });
    pointed = null;
    show();
  };

  const swallow = (event) => {
    event.preventDefault();
    event.stopPropagation();
  };

  const key = (event) => {
    if (event.key !== 'Escape') return;
    swallow(event);
    picker.stop();
  };

  const picker = {
    next() {
      if (told.length) return Promise.resolve(told.shift());
      return new Promise((resolve) => {
        waiting = resolve;
      });
    },
    stop() {
      layer.removeEventListener('mousemove', point);
      layer.removeEventListener('click', pick);
      layer.removeEventListener('mousedown', swallow);
      layer.removeEventListener('mouseup', swallow);
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('scroll', again, true);
      host.remove();
      delete globalThis[KEY];
      tell({ ended: true });
    },
  };

  layer.addEventListener('mousemove', point);
  layer.addEventListener('click', pick);
  layer.addEventListener('mousedown', swallow);
  layer.addEventListener('mouseup', swallow);
  window.addEventListener('keydown', key, true);
  window.addEventListener('scroll', again, true);
  document.documentElement.appendChild(host);
  Object.defineProperty(globalThis, KEY, { value: picker, configurable: true });
  return picker.next();
})()
