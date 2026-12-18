# Restyles are mods the browser writes; reader view is part of the browser

Two features change how a page looks: restyling a site without code
(hiding parts of it, its colours, its font) and reading a page's article
alone. Both were asked for "on the mod system", as a shipped mod where the
mod API can carry it.

**A restyle is a mod.** The restyle panel, the picker that runs in the page
and the code that writes the files are part of the browser, but what they
make is an ordinary mod in the user's mods folder: `restyle-<site>`, with a
`mod.json` whose `styles` name one stylesheet, `restyle.css`. The mods'
own machinery applies it, live, to every page of the site and its frames;
the Mods page lists it with its switch; it is shared as any mod is; safe
mode leaves it out. The panel's state (the parts hidden, the colours, the
font) is kept in the stylesheet's first line, as JSON in a comment, and the
CSS the user writes follows a `/* Your CSS */` line, kept as written. A
`.json` beside the stylesheet was refused: the mods reader takes any other
`.json` in a mod's folder for a layout.

**Reader view is part of the browser, not a shipped mod.** A mod cannot
carry it today: a mod's script runs on the sites its manifest names, never
on every site; a mod has no button in the address field; and a command of
a mod runs in its views, never in a page. Reader view needs all three: to
weigh every page that loads for an article, to offer its button where the
address is, and to open on a command in the page in view. Mozilla's
Readability (0.6.0, Apache-2.0) is vendored in `vendor/readability/` and
run in the page on demand; whether a page has an article is weighed in
Rust, a port of Readability's `isProbablyReaderable`, on what a short
script tells of the page's blocks of text.

## Considered options

- **Restyles kept in the settings, applied by the browser apart from mods**:
  one file fewer, but a second way for a site to be restyled, which the
  Mods page would not list, safe mode would have to know of, and which
  could not be shared.
- **A restyle as a shipped mod with a view**: a view cannot reach into a
  page to pick a part of it, and has no place over the page's corner.
- **Reader view as a page of its own** (`navi://reader?url=…`), as Firefox
  has it: the address would change, going back would return to the page
  instead of leaving reader view, and the article would be fetched again
  without the page's sign-in. It is shown over the page instead, in a
  closed shadow root, with the address and history unchanged.
- **Widening the mod API for reader view** (scripts on all sites, address
  field buttons, commands that run in pages): worth doing for mods in
  general, but each is a permission to design, not a by-product of one
  feature.

## Consequences

Each restyle is a folder in the mods folder, and the browser writes
`restyle.css` again at each change in the panel: what a user writes there
outside the `/* Your CSS */` part is lost then, and the file says so. A
folder named `restyle-<site>` that is not a restyle is never written to or
deleted; the panel says it is in the way. Reader view runs Readability, a
large script, in the page each time it opens; the page's own scripts never
see it, and can still change the page under it. Once mods can run on all
sites and add buttons, reader view could move to a shipped mod.
