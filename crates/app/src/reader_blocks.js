// What a page's document tells of its blocks of text, for the browser to
// weigh whether it has an article (see `browser_core::reader::Readable`):
// the blocks Readability's isProbablyReaderable looks at, in its order.
(() => {
  const nodes = new Set(document.querySelectorAll('p, pre, article'));
  for (const br of document.querySelectorAll('div > br')) nodes.add(br.parentNode);
  const blocks = [];
  for (const node of nodes) {
    if (blocks.length >= 2000) break;
    const className = typeof node.className === 'string' ? node.className : '';
    const visible =
      (!node.style || node.style.display !== 'none') &&
      !node.hasAttribute('hidden') &&
      (!node.hasAttribute('aria-hidden') ||
        node.getAttribute('aria-hidden') !== 'true' ||
        className.includes('fallback-image'));
    blocks.push({
      names: (className + ' ' + node.id).slice(0, 300),
      length: node.textContent.trim().length,
      inListItem: node.matches('li p'),
      visible,
    });
  }
  return { blocks };
})()
