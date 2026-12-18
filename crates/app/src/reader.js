// Reader view, in the page: Readability takes the article out of a copy of
// the document, and it is shown over the page, alone, set for reading, in
// a closed shadow root the page's styles do not reach. The page stays as
// it was under it, at its address: leaving reader view shows it again, and
// going back leaves it as it leaves any page.
//
// A function of Readability, of the look the user likes (see
// `browser_core::reader::ReaderLook`) and of the words read in a minute.
// It gives `{ opened: false }` when the page has no article, else
// `{ opened: true }`, and keeps a reader under a symbol of the global
// registry whose `next()` is a promise of the next thing the user did:
// `{ look }` when they changed it, `{ closed: true }` when they left.
(Readability, look, wordsAMinute) => {
  const KEY = Symbol.for('navi.reader');
  if (globalThis[KEY]) return { opened: true };

  const copy = document.cloneNode(true);
  let article = null;
  try {
    article = new Readability(copy, { charThreshold: 400 }).parse();
  } catch (_) {
    article = null;
  }
  if (!article || !article.content || (article.textContent || '').trim().length < 200) {
    return { opened: false };
  }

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

  const words = (article.textContent || '').trim().split(/\s+/).filter(Boolean).length;
  const minutes = Math.max(1, Math.ceil(words / wordsAMinute));

  const host = document.createElement('navi-reader');
  host.style.cssText =
    'all: initial !important; position: fixed !important; inset: 0 !important; ' +
    'z-index: 2147483647 !important; display: block !important;';
  const root = host.attachShadow({ mode: 'closed' });
  root.innerHTML = `<style>
    :host { all: initial; }
    /* Classes only, never tags or "page": what Readability gives keeps its
       own tags, and that class. */
    .sheet {
      --canvas: #fbfbfa; --ink: #1c1c1e; --ink-2: #5d5d62; --line: #e3e3e0; --field: #f0f0ee;
      --link: #1f5fd6; --mark: #ffffff;
      position: fixed; inset: 0; overflow: auto; outline: none;
      background: var(--canvas); color: var(--ink);
      font-size: var(--size, 19px);
      -webkit-font-smoothing: antialiased;
    }
    .sheet[data-theme="sepia"] {
      --canvas: #f5edda; --ink: #3a2e1f; --ink-2: #7a6a52; --line: #e2d6bb; --field: #ede2c8;
      --link: #8a4b14; --mark: #fbf5e6;
    }
    .sheet[data-theme="dark"] {
      --canvas: #19191b; --ink: #e8e8e4; --ink-2: #a1a1a6; --line: #2f2f33; --field: #242427;
      --link: #8ab4ff; --mark: #303034;
    }
    @media (prefers-color-scheme: dark) {
      .sheet[data-theme="auto"] {
        --canvas: #19191b; --ink: #e8e8e4; --ink-2: #a1a1a6; --line: #2f2f33; --field: #242427;
        --link: #8ab4ff; --mark: #303034;
      }
    }
    .bar {
      position: sticky; top: 0; z-index: 1;
      display: flex; align-items: center; justify-content: center; gap: 8px;
      padding: 10px 16px; background: var(--canvas); border-bottom: 1px solid var(--line);
      font: 500 12px/1 system-ui, -apple-system, "Segoe UI", sans-serif;
      white-space: nowrap;
    }
    .group { display: inline-flex; flex: none; padding: 2px; gap: 2px; border-radius: 8px; background: var(--field); }
    /* The controls of the menu stand in the row while there is room: its
       button shows only when they go into it. */
    .more { display: contents; }
    .more-button { display: none; }
    button {
      all: unset; box-sizing: border-box; height: 24px; min-width: 28px; padding: 0 9px;
      display: inline-flex; align-items: center; justify-content: center;
      border-radius: 6px; color: var(--ink-2); cursor: pointer;
      transition: color 120ms ease-out, background-color 120ms ease-out;
    }
    button:hover { color: var(--ink); }
    button[aria-pressed="true"] { background: var(--mark); color: var(--ink); }
    button:focus-visible { outline: 2px solid var(--link); outline-offset: 1px; }
    .close { margin-inline-start: 8px; border: 1px solid var(--line); }
    /* Too narrow for the row of them (a split, a small window): the size
       stays in the bar, the font, the width and the colours go into the
       menu of its "…" button, each on a row of its own. */
    @media (max-width: 720px) {
      .bar { justify-content: flex-end; padding-inline: 12px; }
      [data-set="size"] { margin-inline-end: auto; }
      .more-button { display: inline-flex; border: 1px solid var(--line); }
      .more-button[aria-expanded="true"] { background: var(--field); color: var(--ink); }
      .close { margin-inline-start: 0; }
      .more {
        display: none; position: absolute; top: calc(100% + 6px); right: 12px;
        flex-direction: column; align-items: stretch; gap: 6px; padding: 6px;
        background: var(--canvas); border: 1px solid var(--line); border-radius: 10px;
        box-shadow: 0 8px 24px rgb(0 0 0 / 0.14);
      }
      .bar.open .more { display: flex; }
      .more .group { display: flex; }
      .more .group button { flex: 1; }
    }
    .text {
      box-sizing: content-box; max-width: var(--measure, 38em); margin: 0 auto;
      padding: 48px 24px 120px; line-height: 1.65;
      font-family: Charter, "Iowan Old Style", "Palatino Linotype", Georgia, Cambria, serif;
      overflow-wrap: break-word;
    }
    .sheet[data-font="sans"] .text {
      font-family: system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
    }
    .sheet[data-width="narrow"] { --measure: 32em; }
    .sheet[data-width="wide"] { --measure: 48em; }
    .site, .meta { font: 500 0.75em/1.4 system-ui, -apple-system, "Segoe UI", sans-serif; color: var(--ink-2); }
    .site { margin: 0 0 12px; text-transform: uppercase; letter-spacing: 0.04em; }
    h1.title { font-size: 1.9em; line-height: 1.2; margin: 0 0 12px; letter-spacing: -0.01em; }
    .meta { margin: 0 0 32px; padding-bottom: 24px; border-bottom: 1px solid var(--line); }
    .content h1, .content h2, .content h3, .content h4 { line-height: 1.25; margin: 1.6em 0 0.6em; }
    .content h2 { font-size: 1.35em; }
    .content h3 { font-size: 1.15em; }
    .content p, .content ul, .content ol, .content blockquote, .content pre, .content figure, .content table { margin: 0 0 1.1em; }
    .content a { color: var(--link); text-underline-offset: 2px; }
    .content img, .content video, .content svg, .content picture { max-width: 100%; height: auto; border-radius: 4px; }
    .content figure { margin-inline: 0; }
    .content figcaption { font-size: 0.8em; color: var(--ink-2); margin-top: 6px; }
    .content blockquote { margin-inline: 0; padding-inline-start: 1em; border-inline-start: 3px solid var(--line); color: var(--ink-2); }
    .content pre, .content code { font-family: ui-monospace, "Cascadia Code", "SF Mono", Menlo, Consolas, monospace; font-size: 0.85em; }
    .content pre { overflow: auto; padding: 12px 14px; background: var(--field); border-radius: 6px; }
    .content table { border-collapse: collapse; display: block; overflow: auto; }
    .content td, .content th { border: 1px solid var(--line); padding: 4px 8px; }
    .content hr { border: 0; border-top: 1px solid var(--line); }
  </style>
  <div class="sheet" tabindex="-1">
    <div class="bar" role="toolbar" aria-label="Reader view">
      <div class="group" data-set="size">
        <button data-value="-1" aria-label="Smaller text">A−</button><button data-value="1" aria-label="Larger text">A+</button>
      </div>
      <button class="more-button" aria-label="Text options" aria-haspopup="true" aria-expanded="false"><svg width="16" height="16" viewBox="0 0 256 256" fill="currentColor" aria-hidden="true"><circle cx="60" cy="128" r="16"/><circle cx="128" cy="128" r="16"/><circle cx="196" cy="128" r="16"/></svg></button>
      <div class="more">
        <div class="group" data-set="font">
          <button data-value="sans">Sans</button><button data-value="serif">Serif</button>
        </div>
        <div class="group" data-set="width">
          <button data-value="narrow">Narrow</button><button data-value="medium">Medium</button><button data-value="wide">Wide</button>
        </div>
        <div class="group" data-set="theme">
          <button data-value="auto">Auto</button><button data-value="light">Light</button><button data-value="sepia">Sepia</button><button data-value="dark">Dark</button>
        </div>
      </div>
      <button class="close" aria-label="Close reader view">Close</button>
    </div>
    <article class="text">
      <p class="site"></p>
      <h1 class="title"></h1>
      <p class="meta"></p>
      <div class="content"></div>
    </article>
  </div>`;

  const sheet = root.querySelector('.sheet');
  const articleElement = root.querySelector('.text');
  const site = article.siteName || location.hostname.replace(/^www\./, '');
  root.querySelector('.site').textContent = site;
  root.querySelector('.title').textContent = article.title || document.title;
  const meta = [article.byline, `${minutes} min read`].filter(Boolean).join(' · ');
  root.querySelector('.meta').textContent = meta;
  // What Readability kept of the page's own markup, which the page
  // already showed: nothing new runs from it.
  const content = root.querySelector('.content');
  content.innerHTML = article.content;
  // The byline is said above the article: the line that said it in the
  // article goes.
  if (article.byline) {
    const plain = (text) => text.replace(/\s+/g, ' ').trim().toLowerCase();
    const byline = plain(article.byline);
    const said = [byline, `by ${byline}`];
    const first = [...content.querySelectorAll('p, div, span, address')].slice(0, 12);
    const line = first.find((element) => said.includes(plain(element.textContent || '')));
    if (line) line.remove();
  }
  if (article.lang) articleElement.lang = article.lang;
  if (article.dir) articleElement.dir = article.dir;

  let current = Object.assign({}, look);
  const apply = () => {
    sheet.dataset.font = current.font;
    sheet.dataset.width = current.width;
    sheet.dataset.theme = current.theme;
    sheet.style.setProperty('--size', current.size + 'px');
    for (const group of root.querySelectorAll('.group[data-set]')) {
      const set = group.dataset.set;
      for (const button of group.querySelectorAll('button')) {
        if (set === 'size') continue;
        button.setAttribute('aria-pressed', String(current[set] === button.dataset.value));
      }
    }
  };
  apply();

  for (const group of root.querySelectorAll('.group[data-set]')) {
    group.addEventListener('click', (event) => {
      const button = event.target.closest('button');
      if (!button) return;
      const set = group.dataset.set;
      if (set === 'size') {
        current.size = Math.min(28, Math.max(14, current.size + Number(button.dataset.value)));
      } else {
        current[set] = button.dataset.value;
      }
      apply();
      tell({ look: current });
    });
  }

  // The menu of the "…" button, in a narrow bar: open until it is pressed
  // again, the page is pressed elsewhere, Escape is, or the bar has room.
  const bar = root.querySelector('.bar');
  const moreButton = root.querySelector('.more-button');
  const menuOpen = () => bar.classList.contains('open');
  const showMenu = (open) => {
    bar.classList.toggle('open', open);
    moreButton.setAttribute('aria-expanded', String(open));
  };
  moreButton.addEventListener('click', () => showMenu(!menuOpen()));
  sheet.addEventListener('pointerdown', (event) => {
    if (menuOpen() && !event.composedPath().some((part) => part === bar)) showMenu(false);
  });
  const narrow = window.matchMedia('(max-width: 720px)');
  const roomChanged = () => showMenu(false);
  narrow.addEventListener('change', roomChanged);

  const overflow = document.documentElement.style.getPropertyValue('overflow');
  const overflowPriority = document.documentElement.style.getPropertyPriority('overflow');
  const key = (event) => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    if (menuOpen()) {
      showMenu(false);
      moreButton.focus();
      return;
    }
    reader.close();
  };

  const reader = {
    next() {
      if (told.length) return Promise.resolve(told.shift());
      return new Promise((resolve) => {
        waiting = resolve;
      });
    },
    close() {
      window.removeEventListener('keydown', key, true);
      narrow.removeEventListener('change', roomChanged);
      host.remove();
      document.documentElement.style.setProperty('overflow', overflow, overflowPriority);
      delete globalThis[KEY];
      tell({ closed: true });
    },
  };

  root.querySelector('.close').addEventListener('click', () => reader.close());
  window.addEventListener('keydown', key, true);
  document.documentElement.style.setProperty('overflow', 'hidden', 'important');
  document.documentElement.appendChild(host);
  Object.defineProperty(globalThis, KEY, { value: reader, configurable: true });
  // The keys scroll the article.
  sheet.focus({ preventScroll: true });
  return { opened: true };
}
