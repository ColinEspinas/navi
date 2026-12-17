# Browser

A desktop web browser: a minimal interface driven from the keyboard, built to
be extended with mods. The product has no name yet.

The vocabulary used here and in the code is defined in [CONTEXT.md](CONTEXT.md).

## Status

Windows only for now. What works today:

- Tabs in a sidebar that folds to a rail, with site icons and loading state.
- A command bar on Arc's chords (`Ctrl+T` for a new tab, `Ctrl+L` on the
  current address) that opens addresses, searches, switches to open tabs,
  returns to visited pages and runs the commands it is given the name of.
  Bangs such as `!w`, `!gh`, `!mdn` are resolved locally.
- A command palette (`Ctrl+Shift+P`): the command bar listing every command
  with its chord.
- Search suggestions, off until the user turns them on in the settings: the
  command bar then lists, after its own rows, the searches that the chosen
  search engine suggests for what is typed (DuckDuckGo, Google and Wikipedia
  have some). What is typed is sent to that engine while it is typed, a
  moment after the last key, without the user's cookies, and without a
  trace in the cache. An address, a search with a bang, a text with a path
  or a mail address in it and what is typed in a private tab are never
  sent. The searches already listed that still complete the text stay
  until the engine answers for it, so the list does not empty at each key.
- A new tab page with the sites visited most.
- A history page (`Ctrl+H`): the pages visited, the last first, searched by
  word and narrowed to a period. A page can be forgotten on its own, or all
  of them at once.
- Ads and trackers are blocked from the first start: requests that EasyList
  and EasyPrivacy name are refused before they leave the computer, and the
  places they would have had in a page are hidden. Annoyances (cookie notices,
  newsletter prompts, social buttons) can be blocked too, and one more list
  followed for the sites of another language.
- The address field says how many requests were refused on the page. Its
  panel counts them by category and has switches for the site: block nothing
  here, or let one category through.
- The settings show what was refused over time: the total, the share of each
  category, the last 30 days and the sites refused most. The count is kept on
  the computer and names who was refused, never the pages visited.
- Four layouts: the tabs in a sidebar on the left or on the right, a tab
  strip over a bar with the address, or one compact row with both. With a
  sidebar, the address can have a bar of its own at the top.
- Find in page (`Ctrl+F`): a bar over the page's corner that marks the text
  as it is typed, says how many times it is there and steps through the
  places (`Enter`, `F3` or `Ctrl+G`; with `Shift`, backwards). A page that
  has its own use for `Ctrl+F` or `Ctrl+G` keeps it.
- Downloads: a file a page gives is saved in the Downloads folder, under a
  name that takes no other file's place. A button beside the address shows
  how far the files have come, and its list (`Ctrl+J`) says the size and the
  time left of each, stops one, or shows one in its folder. A tab opened for
  a file alone closes by itself. The list is kept between runs, in
  `downloads.json` in the profile: the last hundred downloads, with where
  their files are and how they ended, and nothing of where they came from.
  One the browser was closed on comes back as not finished, and one whose
  file was moved or deleted says so. A download is taken out of the list on
  its own, or all of them at once, there or in the settings; the files stay.
- Permissions: a page that wants the camera, the microphone, the screen, the
  user's location, notifications or the clipboard has the user asked, in a
  prompt over the page's corner that does not stop them from going on with
  the page. Allowed or refused, the answer is kept for the site, in
  `permissions.json` in the profile; "Not now" refuses this once. Nothing is
  granted that the user did not allow. `Alt+Shift+A` brings the keys to the
  prompt, where Tab and the arrows go from one answer to the next, Enter
  gives it and Escape puts the question off. The settings list the sites
  with what was decided for each, and forget it for one site or for all of
  them: the site then asks again.
- Signing in: a site that will not answer before the user says who they are
  (HTTP authentication), or a proxy on the way to it, has them asked for a
  name and a password, in a prompt over the same corner of the page. The
  header names who asks. The password is hidden as it is typed, and a line
  under it warns when it would be sent without encryption. The keys are in
  the prompt when it comes: Tab goes from the name to the password and on
  to the buttons, Enter signs in, Escape gives nothing, and `Alt+Shift+A`
  hands the keys to the page and back. Nothing given is kept between runs:
  there is no password store, and the site asks again after a restart.
- What a page says and asks through the browser (`alert`, `confirm`,
  `prompt`, and the question before a page with unsaved work is left or
  reloaded) is put to the user in a prompt of the browser's own, over that
  same corner, under the name of the site that speaks. The page waits, so
  the keys are in the prompt when it comes: Enter agrees, Escape does not,
  and a line to type in has what the page suggests selected. A page is not
  let to choose the words of the question before it is left. What a page in
  another tab says waits until the user goes to it. A tab whose page has
  unsaved work asks before it closes too, and comes into view to ask; a
  page that closes itself takes its tab with it. Closing the browser asks
  the same of every page: it goes once each has closed, and stays if the
  user stays on one, with the tabs of the pages that closed for it kept,
  to load again when gone to. A page that asks again can be stopped from asking, with a
  checkbox in its prompt: what it asks after that is answered for it, as
  not agreed to, until the tab loads a page anew.
- A link for another program (`mailto:`, a call, a meeting, an editor) is
  never opened behind the user's back. The browser asks first, in the same
  prompt, naming the program the system has for it and showing the link;
  with no program for it, it says so. A page that goes to such a link by
  itself is asked about once, until it is loaded anew. Some schemes are
  never handed to the system, as those that reach into Windows itself. The
  program is named on Windows only so far.
- Sites are told less than Chromium tells them when left as it comes. Every
  request says the user does not want their data sold or shared (Global
  Privacy Control). Third-party cookies are refused; a switch in the settings
  gives them back. What a link carries to say who followed it (`utm_source`,
  `fbclid`, `gclid` and the like) is taken out of the address before the
  page is asked for. WebRTC names no address of the local network, nothing is
  connected to or fetched ahead of the user, and the reports a site asks the
  browser to send it in the background are not sent. See [Privacy](#privacy)
  for what it rests on, what was watched working and what it leaves out.
- Full screen: a page that asks for the whole screen, as a video does, gets
  it: the window fills the screen and shows the page alone. Escape gives it
  back, and so does going to another tab. `F11` gives the screen to what is
  in view without the page asking, for as long as the user likes: the tabs
  change under it, the command bar and the find bar open over it, and
  `F11` gives the screen back, from a page that took it too.
- The page's menu: the other button of the pointer on a page opens the
  browser's own menu where the pointer is, with what can be done there. On a
  link: open it in a new tab, download it, copy its address. On an image:
  open it, save it, copy its address. On selected text: copy it, or search
  for it. In a field: cut, copy, paste, select all. Elsewhere: back, forward,
  reload, print. Always: inspect what was pointed at in the developer tools.
- Spelling: a word the system's spelling checker does not know is
  underlined in the fields of a page, and the page's menu asked on it
  offers the words it may have been meant as, written in its place when
  chosen, and to add the word to the dictionary. The words are checked on
  the computer: none is sent anywhere.
- The menus are drawn by the browser, and keep the ways of the system all
  the same. One opens as the button comes up on Windows, and as it goes
  down elsewhere. The menu key or `Shift+F10` asks for the menu of where
  the user is in a page or in a text field: it is there at once, its first
  action under the highlight. In a menu the arrows move, Home and End go to
  the first and the last action, a letter goes to the next action that
  starts with it, Enter or Space takes the action and Escape closes the
  menu. A menu closes when the window is no longer the one in front, or is
  made another size.
- The browser's own text fields (the command bar, the find bar, the search
  of the history, what a prompt asks to be typed) have the menu of a field
  in a page: cut, copy, paste, select all. The field keeps the keys while
  its menu is open, and gets none of them: a key that is not the menu's
  closes the menu.
- A tab's menu: the other button on a tab, in the sidebar or in the strip,
  opens the same kind of menu for that tab, which need not be the one in
  view: reload it, duplicate it, pin or unpin it, copy its address, close
  it, or close every other tab that is not pinned. The tab in view is
  duplicated by a command too, run by its name: it has no chord.
- The tabs are in the order the user gives them: a tab is dragged to another
  place among the others, in the sidebar or in the strip, and the others make
  room where it would land. Let go away from the tabs, it stays where it was,
  and so it does when Escape is pressed while it is carried. With more tabs
  than fit, the list scrolls under a tab carried near either end of it, the
  faster the nearer.
  `Ctrl+Shift+Page Up` and `Ctrl+Shift+Page Down` move the active tab one
  place from the keyboard.
- Pinned tabs: a tab is pinned from its menu or with `Ctrl+D`, and unpinned
  the same way. The pinned tabs come first. In the sidebar a hairline rules
  them off from the others; in the strip they are narrow and show their
  icons only. A pinned tab has no close button, though it closes as any tab
  does from the keyboard, its menu or the middle button, and closing the
  other tabs leaves it open. A tab is moved among those of its kind only,
  and a new tab opens after the pinned ones. The pinned tabs come back at
  every start, for a user who starts without their other tabs too.
- Private tabs: `Ctrl+Shift+N` opens a tab that leaves nothing behind.
  Where it goes is not added to the history, the session does not keep it,
  it is not reopened once closed, and what it decides about permissions is
  not kept. What sites store for it (cookies, their storage, the cache) is
  in memory only, apart from the other tabs', shared by the private tabs
  open at one time and gone when the last of them closes. What a private
  tab opens is private too. Sites are told and refused the same as
  everywhere, and what the blocker refuses a private tab is counted for
  its page only, not in the figures that are kept. A private tab wears a
  mark in place of its site's icon, and
  the address field says "Private". What is downloaded stays, and stays
  listed. It does not hide the user from the sites they visit, nor from
  their network.
- A page that stops working, because it crashed, ran out of memory or was
  ended from outside the browser, says so where it was, with a button that
  reloads it (`Ctrl+R` does the same). Its tab stays, and so do the others:
  each page runs apart from the browser. Going to another address brings the
  tab back too. What was typed in the page is lost.
- A page that could not be loaded says why where it would be, in the
  browser's own words: no connection, a site that was not found, that refused
  the connection or took too long to answer, a certificate that is not
  trusted, an address that is not allowed. A button tries again (`Ctrl+R`
  does the same). The address stays in the address field, to be corrected
  there, and nothing of it goes to the history. There is no going on to a
  site whose certificate is not trusted.
- `Ctrl+Shift+C` copies the address of the page. That, and a page's new zoom,
  is told for a moment over the page's corner.
- `Ctrl+U` opens the source of the page, or of a file, in a tab next to it.
  The source is at an address of its own (`view-source:` before the page's),
  which the session restores and the history does not keep.
- Settings (`Ctrl+,`), sorted in tabs: startup and search engine; theme,
  motion and layout; the blocker, the cookies, the permissions, the history
  and clearing it, the list of downloads and forgetting it; the keyboard
  shortcuts. They are kept in `settings.json` in the profile.
- The usual keys while a page has the keyboard: close, reopen, next and
  previous tab, tab by number, back, forward, reload, zoom, print, developer
  tools. A page that has its own use for `Ctrl+P`, `Ctrl+D`, `Ctrl+U` or the
  keys that find keeps it.
  While a page loads, the button that reloads stops it instead.
- Started with the address of a page or the path of a file, as another
  program does to have a link opened, the browser opens it in a new tab.
  Started while it already runs on the same profile, it starts nothing new:
  the window that is there comes forward and opens what was given.
- The session is restored on start; only the active tab is loaded, the others
  stay asleep until used.
- Light and dark, following the system or the settings. Sites are told the
  same, so those with a dark version show it.

Not built yet: mods, changing the keymap, a password store, Linux and macOS.
On macOS the menus are to be the system's own, as its users expect of every
application; on Windows and Linux they stay the browser's, as they are in
the browsers of those systems.
A download under way ends when the browser is closed: the list names it as
not finished at the next start, and there is no way yet to take it up again.

Nothing is done yet against a site recognising the browser by what it can
read of the machine (fonts, canvas, screen, graphics card). There is no mode
that keeps to HTTPS, and no choice of an encrypted DNS.

## Building

Requirements: Rust (the toolchain is pinned in `rust-toolchain.toml`), Visual
Studio 2022 build tools with the Windows SDK, and CMake and Ninja. With
[mise](https://mise.jdx.dev) the last two come from `mise.toml`:

```sh
mise install
mise exec -- cargo run -p browser
```

The first build downloads the Chromium Embedded Framework (about 1 GB) into
`.cef/`, where it survives `cargo clean`.

```sh
mise exec -- cargo test --workspace
mise exec -- cargo clippy --workspace --all-targets
```

Two environment variables help while developing:

- `BROWSER_PROFILE=<directory>` uses another profile, leaving your own tabs
  and history alone.
- `BROWSER_LOG=info|debug|trace` says more on the terminal.

## How it is put together

Five crates, each a small interface over what it hides:

| Crate | What it is | Knows about |
| --- | --- | --- |
| `crates/core` (`browser-core`) | The browser's own logic: the session, what typed text means, the keymap, the history, suggestions, the settings, the permissions decided for each site, the list of downloads. | Nothing but itself. No UI toolkit, no engine: all of it is tested without a window. |
| `crates/fndn` | The [fndn](https://github.com/ColinEspinas/fndn-ui) design system for GPUI. Tokens and icons are generated from fndn's spec files at build time. | GPUI. |
| `crates/engine` | The web engine: pages, where they go in the window, what happens in them, which of their requests may leave, and what their documents are kept from displaying. | Chromium (through CEF) and Win32. Nothing outside this crate knows Chromium. |
| `crates/blocker` | Whether a request is for an ad, a tracker or an annoyance, what of them to hide in a page, the filter lists that say so, kept on disk, and the count of what was refused. | Brave's `adblock` engine. No UI toolkit, no web engine, no network. |
| `crates/app` (`browser`) | The shell: the window, the sidebar, the top bar and its tab strip, the command bar, the built-in pages, and the loop that keeps the engine working. | The four crates above. |

A few rules hold the design together:

- **The session is the truth.** Keys, buttons and page events change the
  session; one function, `Shell::settle`, then makes the pages, the keyboard
  and the saved profile follow. Which pages must exist is computed by the pure
  function `browser_core::pages::plan`.
- **One path for every key.** A key becomes a `Chord` whether it came from the
  UI toolkit or from a page, the keymap turns it into a `Command`, and
  `Shell::run` runs it.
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

### Blocking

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

### Privacy

What Chromium does by itself is cut down in the engine, behind its interface:
the shell only says whether third-party cookies are refused, and gives the
function that cleans an address.

- `engine::privacy` starts Chromium with features turned on and off, and
  sets preferences of the profile once it is there. On: Global Privacy
  Control (`Sec-GPC: 1` on every request, `navigator.globalPrivacyControl`
  true), and a cache and connections kept apart by the site of the page that
  asked. Off: the Reporting API and Network Error Logging, and what Chromium
  158 has left of the advertising APIs of the Privacy Sandbox. Preferences:
  third-party cookies refused, WebRTC limited to the route the page itself
  takes, no prediction (no DNS lookup, connection, fetch or rendering ahead
  of the user), and sites that declare one owner kept apart. Chromium's own
  traffic was already off: sync, updates of its parts, the pings of links,
  the measurements it sends its maker.
- `browser_core::tracking` is the pure part of cleaning an address: the
  names of the tracking parameters, and `clean`, which gives the address
  without them and touches nothing else in it. The engine asks it, through
  `AddressCleaner`, each time the page in a tab is about to be fetched,
  redirects included, and nothing leaves for the first address.

Every name was read in the sources of Chromium 158 and of CEF. Watched
working on local pages: the header and the script value of Global Privacy
Control, on a page and on what it fetches; a frame of another site kept from
its cookies, and given them back by the switch; WebRTC naming no address;
the parameters taken out of a link to another site, with the way back intact;
and Chromium taking each preference. Not watched: the reports, prediction,
and the partitioned cache, which show only in what does not happen. With
`BROWSER_LOG=debug` the engine logs the features it asked for and, for each
preference, whether Chromium knows it, took it, and what it holds afterwards.

What is not covered, and what it costs:

- Nothing makes the browser look like another to a page that reads the
  machine. Sites that ignore Global Privacy Control are not held to it, and
  it is turned on through a feature Chromium keeps for its tests: a later
  Chromium may drop it, and then it must be done another way.
- Tracking parameters are taken out where a tab goes, not from the requests
  inside a page, not from a link that stays on its site, and not from an
  address that is copied. Only parameters known by name on every site are
  taken out: a few dozen, on purpose. A link to unsubscribe is left whole.
- With third-party cookies refused, something embedded in a page (a login, a
  comment box, a video of an account) may not know the user: the switch in
  the settings is for that, and it is for all sites at once. A site still
  keeps the cookies it marked as kept apart for each site it is part of.
- WebRTC still works, by one route only: two machines on the same network
  may be connected through a server where they could have been directly.
- Pages may open a little later, with no connection made ahead.
- A page's address typed without `https://` is taken as HTTPS, except for
  this machine and bare IP addresses; a link or a typed `http://` is followed
  as it is, without a warning. Chromium's Safe Browsing is left as CEF has
  it.

### Motion

Motion follows fndn's motion book, and all of it goes through `fndn::motion`:

- A change is a transition, never a replayed animation. `motion::follow`
  gives a value that goes where it is sent from wherever it is, so a fold
  toggled twice turns around instead of jumping.
- Timings are the named ones of the design system (`Timing::FAST`, `MOVE`,
  `REVEAL`, `POPUP`, `GLIDE`), taken from its tokens.
- The command bar opens and closes at once, from the pointer too: it is used
  many times a day.
- What a key does is drawn at once; what the pointer does may take the time of
  a transition. The shell keeps track of which was used last. The one
  exception is a list's highlight, which glides under the arrow keys too.
- A tab that is dragged is under the pointer, and the others travel to make
  room where it would land. A tab pinned or unpinned with the pointer
  travels to its new place too. Moved, pinned or unpinned from the keyboard,
  a tab is in its new place at once, and so is one that Escape puts back.
- A list scrolls under a tab carried near an end of it at the pace the
  pointer sets, with reduced motion too: it is how the tab gets there.
- Nothing plays when the window is first drawn: restored tabs are simply there.
- With "Animation effects" turned off in Windows, or motion set to reduced in
  the settings, travel is dropped and fades stay.

The agent skills in `.claude/skills/` are the ones fndn names for design work
(see `NOTICE`). Read `animate` and `choreograph` before adding motion, and
`review-animations/STANDARDS.md` before calling it done.

### Edges

fndn edges a surface with a ring, a shadow spread by one pixel, and not with a
border. GPUI rounds the shape of a shadow outward to whole device pixels, so
on a display scaled by 125% such a ring comes out two pixels wide. Shadow
stacks therefore go through `fndn::Elevated::elevated` and never through
`.shadow(...)` directly: it draws the rings itself, one whole device pixel
for a pixel of the spec, with corners concentric to the surface's, and leaves
the blurred layers to GPUI.

### How pages share the window with the shell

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

A page that is resized names its icon again, sometimes many times. The engine
fetches an icon once for each address it is named at, and the shell keeps the
picture it has when the same one comes back: replacing it would blink.
