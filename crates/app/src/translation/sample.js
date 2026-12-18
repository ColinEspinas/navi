// What a page's document tells of its language, for the browser to tell
// which it is in (see `browser_core::translation::detect`): the language
// its root names, if any, and the start of its text.
(() => {
  const LENGTH = 4000;
  const root = document.documentElement;
  const meta = document.querySelector('meta[http-equiv="content-language" i]');
  const lang = (root && root.getAttribute('lang')) || (meta && meta.content) || '';
  let sample = '';
  for (const node of document.querySelectorAll('p, h1, h2, h3, li, td, blockquote')) {
    const text = node.textContent.replace(/\s+/g, ' ').trim();
    if (text.length > 20) sample += ' ' + text;
    if (sample.length >= LENGTH) break;
  }
  if (sample.trim().length < 200 && document.body) {
    sample = document.body.innerText;
  }
  const running = globalThis[Symbol.for('navi.translate')];
  return {
    lang: lang.split(',')[0].trim(),
    sample: sample.slice(0, LENGTH),
    translated: Boolean(running && !running.stopped),
  };
})()
