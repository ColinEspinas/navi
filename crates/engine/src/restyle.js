// Gives a document that is shown the styles the user adds to its looks
// now, in place of those it took as it loaded (see hiding.js): the sheet
// marked as theirs is taken out, and one with `styles` goes where it was.
// A document that had none takes them after the sheet that hides parts of
// it, as it would have as it loaded. Empty `styles` only takes the old out.
(styles) => {
  try {
    const MARK = 'naviModStyles';
    const sheets = [...document.adoptedStyleSheets];
    let at = sheets.findIndex(sheet => MARK in sheet);
    if (at >= 0) {
      sheets.splice(at, 1);
    } else if (!styles) {
      return;
    } else {
      const hiding = sheets.findIndex(sheet => 'hidesParts' in sheet);
      at = hiding >= 0 ? hiding + 1 : sheets.length;
    }
    if (styles) {
      const sheet = new CSSStyleSheet();
      sheet[MARK] = true;
      try {
        sheet.replaceSync(styles);
      } catch (_) {
        // The user's styles are theirs to get right.
      }
      sheets.splice(at, 0, sheet);
    }
    document.adoptedStyleSheets = sheets;
  } catch (_) {
    // Not a document that takes stylesheets.
  }
}
