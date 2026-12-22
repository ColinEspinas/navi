# How it is put together

The crates, the rules that hold the design together, and the parts that took
some working out. The words used here are defined in
[CONTEXT.md](../CONTEXT.md).

Seven crates, each a small interface over what it hides:

| Crate | What it is | Knows about |
| --- | --- | --- |
| `crates/core` (`browser-core`) | The browser's own logic: the session, what typed text means, the keymap, the history, suggestions, the settings, the permissions decided for each site, the list of downloads. | Nothing but itself. No UI toolkit, no engine: all of it is tested without a window. |
| `crates/fndn` | The [fndn](https://github.com/ColinEspinas/fndn-ui) design system for GPUI. Tokens and icons are generated from fndn's spec files at build time. | GPUI. |
| `crates/engine` | The web engine: pages, where they go in the window, what happens in them, which of their requests may leave, and what their documents are kept from displaying. | Chromium (through CEF) and Win32. Nothing outside this crate knows Chromium. |
| `crates/blocker` | Whether a request is for an ad, a tracker or an annoyance, what of them to hide in a page, the filter lists that say so, kept on disk, and the count of what was refused. | Brave's `adblock` engine. No UI toolkit, no web engine, no network. |
| `crates/updater` | Updates: the signed manifest of a release, the package checked against its digest, and the exchange of the installed version for it at start, all of it or none. Holds the profile while the browser runs. | Neither the engine nor the network: the application fetches. |
| `crates/app` (`browser`) | The shell: the window, the sidebar, the top bar and its tab strip, the command bar, the built-in pages, and the loop that keeps the engine working. A library, run by the program `navi-app` or by the next crate. | The five crates above. |
| `crates/windows-dll` | The browser as `navi.dll`, which Chromium's sandbox launcher, shipped as `navi.exe`, runs on Windows: the only way for pages to run in Chromium's sandbox (see [privacy.md](privacy.md)). | The shell, and the engine, told what the launcher gave. |

A few rules hold the design together:

- **The session is the truth.** Keys, buttons and page events change the
  session; one function, `Shell::settle`, then makes the pages, the keyboard
  and the saved profile follow. Which pages must exist is computed by the pure
  function `browser_core::pages::plan`.
- **One path for every key.** A key becomes a `Chord` whether it came from the
  UI toolkit or from a page, the keymap turns it into a `Command`, and
  `Shell::run` runs it. A key's command about one tab is given the tab the
  user points at, when it is not the active one (`crate::aimed_tab`), or
  every tab picked with it (`browser_core::tab_selection`).
- **The engine is asked, never driven.** Every request to the engine is queued
  and carried out when the engine is pumped from the top of the event loop, so
  the shell can call it from anywhere. Placing the visible page is the one
  exception: it happens at once, in step with the frame being drawn.
- **A built-in page is a tab like another.** The new tab page, the settings and
  the history page have an address (`about:newtab`, `about:settings`,
  `about:history`), so they are listed,
  closed, reopened and restored as any tab. The engine holds no page for them:
  the shell draws them in the page area.
- **Views show and report.** The sidebar, the page area and the command bar
  are given what to show and say what the user asked for; they change nothing
  themselves.
- **What can be a mod is one.** `browser_core::mods` reads manifests and says
  what is in force: the search engines, the tracking parameters, the keymap.
  The browser's own are manifests in `mods/`, compiled into the program and
  read by the same code as the user's, so a feature that is a mod is one the
  user can turn off, copy and change. The module reads no file: the shell's
  `profile_mods` hands it the manifests of the profile's folder and reads
  them again when the window comes back to the front. A manifest is followed
  whole or not at all, and a mod whose file breaks goes on as it last read
  well.

## Several windows

Each normal window has a session of its own, with a copy of the part every
normal window shares (`browser_core::session::Shared`: the spaces, the
pinned tabs, the favorites, the folders and live folders, the pinned
splits). The browser keeps the copy in force, which window holds the page of
each pinned tab and favorite awake (`browser_core::windows::Holders`), the
order the windows were last in front, and what each last gave of itself to
be saved (`crate::browser::windows`).

`Shell::settle` does two things first in a normal window. It claims the
pinned tabs and favorites it has awake: the window that held one gives it up
(it sleeps there, and its space goes back to the tab before), and its page
moves over as it is, with what that window knew of it (`Carried`: its
downloads, what it asks and waits on, its translation, reader view). Then,
when its copy of the shared part differs from the browser's, it publishes
it, and every other normal window follows at once. A window that follows or
gives up a page does neither itself while that goes on, so no window is
updated from inside its own update.

A tab of a window's own moves to another window by the same path
(`browser::move_tabs`): taken out of the session with its page, taken in
there. A mini window's "Open in space" is that move to the window in front.
So is a tab dragged out of its window (`shell/tab_carry.rs`): GPUI keeps one
drag for the whole application, and the window the tab was taken in
(`tab_drag::Taken`) follows the pointer past its edge, finds the window
under it (`crate::screen`: the system's answer on Windows, the browser's
windows front first elsewhere) and has that one show the landing as links
do; let go there, or over no window, the tab moves.

The engine's keyboard is one for every window: a window gives it to its
page or takes it back as it comes to the front, and a request from a window
behind another is dropped by the engine, as focusing that window would
bring it forward.

`session.json` holds the window in front as one window always did, the
others beside it (`other_windows`), and the windows closed while others
stayed (`closed_windows`): a reader that knows nothing of the others still
finds the front window whole.

## Blocking

Three parts, none of which knows the two others' insides:

- The engine asks a `RequestFilter` before each request a page makes for a
  resource, on Chromium's network thread, and refuses the request when the
  answer is no. It is never asked about the page the user chose to go to.
  It asks a `Hider` as each document of the web takes its place, in a page
  or in a frame, and has the document adopt the stylesheet it is answered.
  The page's own document is then asked for the classes and ids of its
  elements, a few at a time as they come, and given the rules the hider says
  they lead to. A script the engine runs in the document does both. It is
  started and asked through Chromium's developer tools protocol, with none of
  the protocol's domains turned on. The page has no way to call the browser:
  it is asked, as often as the engine chooses, and what it tells is read as
  its own word, short and of names only.
- `blocker::Blocker` answers whether a request is named by the filter lists
  of the categories that are wanted, and for which category. It holds one set
  of rules per category, and an exception in one spares a request from the
  others, as it would in a single set. From the address of a page, it also
  says what to hide in it: `Blocker::hides` gives a `Hidden`, the CSS
  selectors the lists name there and the stylesheet that stops the page from
  displaying them. The rules made for all sites are too many for one
  stylesheet, so they are looked up for the classes and ids a page turns out
  to have: `Blocker::hides_named` is told those and gives the rules to add.
  Only hiding is followed, not the rules that run a script in a page or
  change its styles. `blocker::Library` keeps the lists in the profile, says
  which are due (every two days), and keeps each category's compiled rules
  beside them so that a start does not parse megabytes of rules.
  `blocker::Ledger` counts the refusals: by category, by day (90 days are
  kept) and by the site refused.
- `app::blocking` joins them. Its `Guard` is the filter and the hider given
  to the engine: the settings, the current blocker and the counts behind
  locks. Where the user has the blocker leave a site alone, or lets a
  category through, nothing of it is hidden either. It also counts what was
  refused to each page since that page was last loaded. Its `Blocking` reads
  the library when the browser starts, has the engine fetch the lists that
  are due (through Chromium's network stack, without cookies), builds the
  next blocker off the main thread, and saves the ledger.

Until the lists have arrived on the very first start, nothing is refused nor
hidden. A request that is redirected is asked about again where it is sent:
one redirected to what the lists refuse does not leave. A site's service
worker is refused what the site's pages are; what it was refused is counted
in the totals and for no page, since no page asked. What is not covered
yet: a WebSocket does not pass the filter, as CEF does not tell of the
request that opens one. Of what the lists say to hide, the rules made for all
sites that are looked up by class and id are not followed in the documents of
frames, which are not asked for theirs; nothing is hidden inside a shadow
tree; and a page that is open keeps what it had when the settings change,
until it is loaded again. The stylesheet is the page's to see and to
overrule: a rule of the page's own that insists on showing something can win
over it.

What the engine itself is kept from telling sites is in [privacy.md](privacy.md).

## Motion

Motion follows fndn's motion book, and all of it goes through `fndn::motion`:

- A change is a transition, never a replayed animation. `motion::follow`
  gives a value that goes where it is sent from wherever it is, so a fold
  toggled twice turns around instead of jumping.
- Timings are the named ones of the design system (`Timing::FAST`, `FAST_OUT`, `MOVE`,
  `REVEAL`, `POPUP`, `SLOW`, `GLIDE`), taken from its tokens.
- What a key does moves as what the pointer does: a shortcut folds the
  sidebar, brings a tab or opens a card with the same transition as a click.
  fndn for the web draws a key's change at once; here the transitions are
  short enough to play under a key, and `Timing::unless` is kept for the
  change that has nothing to show.
- The command bar comes as a popup does and leaves faster. It has the keys
  from its first frame, so nothing typed while it comes is lost.
- A tab that is dragged is under the pointer, and the others travel to make
  room where it would land. A tab pinned or unpinned travels to its
  new place too, by the pointer or by a key, and so does one that Escape
  puts back.
- A list scrolls under a tab carried near an end of it at the pace the
  pointer sets, with reduced motion too: it is how the tab gets there.
- Nothing plays when the window is first drawn: restored tabs are simply there.
- The card of a peek arrives as a dialog does over the dimmed page: it fades
  in and rises a little. The engine's page can do neither, so it is put in
  the card once the card is in its place, and the card is gone at once when
  the peek is closed: only the dimming fades out.
- With "Animation effects" turned off in Windows, or motion set to reduced in
  the settings, travel is dropped and fades stay.

The agent skills in `.claude/skills/` are the ones fndn names for design work
(see `NOTICE`). Read `animate` and `choreograph` before adding motion, and
`review-animations/STANDARDS.md` before calling it done.

## A translucent window

What is behind the window shows through its frame only, and `material.rs`
in the app is all there is to it: what each window's background is made of,
how much of the canvas covers it, and the colours that read on it. A part of
the frame is drawn through `material::frame`, which gives everything in it
those colours in place of the theme's (`fndn::toned`), so a component needs
to know nothing of where it lies. What a view reads of them itself, before
its elements are laid out, comes from `material::frame_colors`. What is
drawn over a page goes through neither, and is filled with an opaque colour.

## Edges

fndn edges a surface with a ring, a shadow spread by one pixel, and not with a
border. GPUI rounds the shape of a shadow outward to whole device pixels, so
on a display scaled by 125% such a ring comes out two pixels wide. Shadow
stacks therefore go through `fndn::Elevated::elevated` and never through
`.shadow(...)` directly: it draws the rings itself, one whole device pixel
for a pixel of the spec, with corners concentric to the surface's, and leaves
the blurred layers to GPUI.

GPUI draws a blurred layer under the whole of its element. A surface that
shows a page through it, as the card of a peek does, would be darkened by its
own shadow: `Elevated::elevated_around` draws the layers outside the
surface's shape only.

## How pages share the window with the shell

A page is a child window of the browser's window, drawn by Chromium. The shell
is drawn by GPUI *above* it and leaves the page area unpainted. This relies on
two patches to GPUI's Direct3D renderer, kept in `vendor/gpui_renderer_d3d11`
(search for `PATCHED (browser)`):

- its composition target is created above the window's children instead of
  below them;
- a second target, below the children, is filled with one colour: the
  backdrop.

When the sidebar folds, the page area follows its edge frame by frame. The
page's window is placed in the same frame as the shell is drawn, but Chromium
repaints a resized page a few frames late. While a page grows, the strip it
has not painted yet shows the backdrop instead of nothing, which is black. The
backdrop is kept the colour of the active page's own background, which the
engine asks the page for, so the strip is not told apart from the page. The
page's content still takes its new width those few frames late.

Two pages can be in view at once: the active tab's, and the page of the peek
over it. The engine knows nothing of peeks: it shows one page above the
visible one, in an area of its own (`engine::layout`). The window of the
page above is over the other's wherever they overlap, and is cut to the
rounded corners it is given; the page beneath leaves the pointer to the
shell, which hears a press on it. Since the shell is drawn above every page,
what it draws over the page beneath would lie over the page above too: the
dimming is drawn around the card and not under it, and nothing else is drawn
over the page beneath while it is dimmed.

In the session a peek is held as a tab is, with an id of its own, though it
is not among the tabs: what its page reports is taken in as for any page and
changes nothing of the tab under it. Kept, it joins the tabs under the same
id, so its page goes on as it is.

A page that is resized names its icon again, sometimes many times. The engine
fetches an icon once for each address it is named at, and the shell keeps the
picture it has when the same one comes back: replacing it would blink.

## Pages in Chrome's style, and extensions

On Windows each page is made in Chrome's style (`win32::page_window`):
under the hood a tab of Chrome, in a window of Chrome's that CEF puts in the
child window the shell gives. Extensions need it: in Alloy's style CEF 158
runs none. For the same reason drawing pages off-screen, which would let the
shell draw over them, is set aside on Windows and macOS: a page drawn
off-screen is in Alloy's style.

Chrome's style brings Chrome's interface with it, and `engine::chrome_ui`
keeps it out:

- the commands of Chrome's keys are taken and not run (`ChromeCommands`),
  except zooming, which the page needs; the shell's keys reach it first;
- no icon of Chrome's location bar nor button of its toolbar is made, so no
  bubble is anchored to them;
- the status and zoom bubbles are off in each page's settings; the
  preferences behind the download bubble, translation, Chrome's password
  manager and print preview are set off, so printing opens the system's
  dialog;
- Chrome restores its own session after a crash, in a window of its own:
  its session files are removed from the profile before the engine starts
  and after it stops (`forget_sessions`);
- a page in Chrome's style is transparent where its document paints
  nothing: the window behind it is painted the document's colour, and so is
  the canvas of a document without a background;
- each page is a window of one tab to Chrome, of its "popup" kind. When it
  is to show a tab and finds no window of tabs (a tab an extension opens,
  its options, the confirmation once one is added, which Chrome anchors to
  a new tab page) Chrome makes one. Every browser Chrome makes by itself
  is given `chrome_ui::ChromeWindows` (the process handler's
  `default_client`): its window is hidden and put off every screen, what
  it was to show is told to the application (`Event::Shown`), which opens
  it in a tab, private or not as the window's storage, and the window is
  closed from the loop once Chrome is done making it. Closing it at once
  crashed Chrome, which shows the window after making it.

Everything else the engine does with a page held as before: its menus,
dialogs, prompts, downloads, file pickers, find, developer tools, popups
into peeks, logins, the blocker, the preferences, zoom, fullscreen,
printing, the inert pages under the shell's overlays, and the keyboard.

Extensions are Chrome's, kept in the profile's storage
(`engine/default/Extensions` and Chrome's preferences there).

- **Adding.** The Chrome Web Store works: Chrome's `webstorePrivate` is
  there, and Chrome's own dialog asks the user; there is no other way to
  add from the store. Its package reaches CEF's download handler, which
  leaves it to Chrome when it comes from `clients2.google.com` for a page
  of the store (`extensions::is_from_web_store`); the other downloads go
  on as before. `disable-extensions` is no longer passed, and
  `disable-default-apps` keeps out the extensions the registry names for
  Chrome and Chrome's preinstalled apps.
- **The list.** `extensions::list` reads `extensions.settings` through
  CEF's preferences, leaving out Chrome's component extensions, themes and
  apps; an extension loaded from a folder has its manifest read there. Its
  name is read in the user's language from its `_locales`, its icon is
  the smallest of 32 pixels or more, and what it set of the browser's
  preferences is named (see [privacy.md](privacy.md)). The shell asks for
  it each time the panel opens.
- **The popup** (`engine::extension_popup`) is a browser in Alloy's style
  in a window of its own, without a frame, owned by the shell's window
  (`win32::popup_window`), placed over the panel in screen coordinates
  and cut to its corners. Its own window, because the shell draws above
  every child window; Alloy's style, because in Chrome's the popup would be
  a tab of a window of its own and `tabs.query({ active, currentWindow })`
  would answer the popup itself. A browser in Alloy's style has no window
  of Chrome's, so Chrome answers with the window last active, the page the
  user is on. It takes the size its document asks for, between 25×25 and
  800×600 as in Chrome; `Escape` closes it; it closes when the window
  moves; a window it opens becomes a tab. Its storage is the private
  windows' only for an extension that runs apart there (`split`), as in
  Chrome.
- **Not done.** `activeTab` is not granted when the user opens a popup:
  CEF has no way to say an extension's action was used. An extension that
  asks only for windows of the "normal" kind finds no page.
- **macOS.** CEF as it is published cannot make a browser in Chrome's
  style inside an `NSView` (CEF issue 3294). The engine is built with a
  CEF patched for it ([ADR 0006](adr/0006-own-cef-build-for-extensions-on-macos.md)):
  each page is a browser in Chrome's style in its holder view
  (`mac::page_window`), and extensions run as on Windows. The popup is in a
  window of its own without a frame, which the host window owns as a child
  window (`mac::popup_window`, `mac::place_popup`); the windows Chrome makes
  by itself are put away the same way (`mac::put_away`). Built with CEF as
  published, pages come out in Alloy's style and no extension runs, though
  the button is offered.
