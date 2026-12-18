// Hides parts of the document it runs in: `css` is the stylesheet that stops
// them from being displayed. With `watch`, it also gives a watcher, which
// tells the classes and ids the document's elements have, as they come.
// `styles` is what the user adds to the looks of the document, if anything:
// a stylesheet of its own, so that nothing in it can undo a rule of `css`.
//
// The rules go in stylesheets made here and adopted by the document, not in
// a <style> element: a page's content security policy can refuse an element,
// and its scripts can take one out by accident.
(css, watch, styles) => {
  try {
    // The first stylesheet says the document is seen to. One that comes
    // back from the back-forward cache starts again with all it had: it is
    // left as it was, and its watcher goes on.
    const MARK = 'hidesParts';
    for (const sheet of document.adoptedStyleSheets) {
      if (MARK in sheet) return sheet[MARK];
    }
    const adopt = css => {
      const sheet = new CSSStyleSheet();
      // A rule the engine cannot read is dropped, and no other.
      sheet.replaceSync(css);
      document.adoptedStyleSheets.push(sheet);
      return sheet;
    };
    const first = adopt(css);
    first[MARK] = null;
    if (styles) {
      try {
        // Marked, for the styles to be replaced while the document is
        // shown: see restyle.js.
        adopt(styles).naviModStyles = true;
      } catch (_) {
        // The user's styles are theirs to get right: hiding goes on.
      }
    }
    if (!watch) return null;

    const classes = new Set();
    const ids = new Set();
    // The names not told yet.
    const newClasses = [];
    const newIds = [];
    // What answers the browser, while it waits to be told.
    let waiting = null;
    let timer = 0;
    let last = 0;

    const note = (known, unknown, name) => {
      if (name.length === 0 || name.length > watch.longest || known.has(name)) return;
      known.add(name);
      unknown.push(name);
    };
    const look = element => {
      const names = element.classList;
      for (let i = 0; i < names.length; i++) note(classes, newClasses, names[i]);
      const id = element.id;
      // The names are told with spaces between them.
      if (typeof id === 'string' && !/\s/.test(id)) note(ids, newIds, id);
    };
    const lookIn = node => {
      if (node.nodeType !== 1) return;
      look(node);
      for (const element of node.querySelectorAll('[class],[id]')) look(element);
    };
    const tell = () => {
      timer = 0;
      if (!waiting || newClasses.length + newIds.length === 0) return;
      const told =
        newClasses.splice(0, watch.atOnce).join(' ') + '\n' + newIds.splice(0, watch.atOnce).join(' ');
      last = Date.now();
      const answer = waiting;
      waiting = null;
      answer(told);
    };
    // The first names are told at once, the next ones a pause after the
    // last: a document that keeps changing is not told of at each change.
    const plan = () => {
      if (waiting && !timer && newClasses.length + newIds.length > 0) {
        timer = setTimeout(tell, Math.max(0, last + watch.pause - Date.now()));
      }
    };
    const observer = new MutationObserver(changes => {
      for (const change of changes) {
        if (change.type === 'attributes') look(change.target);
        else for (const node of change.addedNodes) lookIn(node);
      }
      // A document with names without end is no longer listened to.
      if (classes.size + ids.size >= watch.inAll) observer.disconnect();
      plan();
    });
    observer.observe(document, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['class', 'id'],
    });
    if (document.documentElement) lookIn(document.documentElement);

    const watcher = {
      // Adds `css` to what is hidden, then waits for names not told yet.
      next(css) {
        if (css) adopt(css);
        return new Promise(resolve => {
          waiting = resolve;
          plan();
        });
      },
    };
    first[MARK] = watcher;
    return watcher;
  } catch (error) {
    // Not a document that takes stylesheets: nothing is hidden in it.
    return null;
  }
}
