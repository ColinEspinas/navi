# Privacy

What the browser keeps sites from learning, what that rests on, what was
watched working, and what it leaves out. The blocker is described in
[architecture.md](architecture.md#blocking).

Pages run in Chromium's sandbox, as Navi ships: the
processes that run pages, and the one that draws them, are kept by the
system from the files, the other programs and the network of the user, so
that a page that takes one over through a fault of Chromium holds only that
process. On Windows the program, `navi.exe`, is CEF's sandbox launcher,
and the browser is a library it runs (`crates/windows-dll`): a program of
our own cannot start sandboxed processes without being built as part of
Chromium. On macOS each helper process starts the sandbox itself, from the
library CEF ships in its framework. Watched working: on Windows, the pages
run with the system's lowest integrity level, the drawing process with a
low one, as in Chrome, and logins were saved and filled, WebGL ran and a
video played; on a Mac, the system says every helper process is sandboxed,
and pages, a peek and a mod's styles worked.

What Chromium does by itself is cut down in the engine, behind its interface:
the shell only says whether third-party cookies are refused, and gives the
function that cleans an address.

- `engine::privacy` starts Chromium with features turned on and off, and
  sets preferences of the profile once it is there. On: Global Privacy
  Control (`Sec-GPC: 1` on every request, `navigator.globalPrivacyControl`
  true), and a cache and connections kept apart by the site of the page that
  asked. Off: the Reporting API and Network Error Logging, and what Chromium
  158 has left of the advertising APIs of the Privacy Sandbox, and the
  search for screens and speakers to cast to, which asks the local network
  who is there without being asked to. On macOS, names are looked up by
  the system and not by Chromium's own DNS client: that client talks to the
  network's name server itself, most often the router, and macOS answers
  that with a question to the user about finding devices on local networks.
  Secure DNS is Chromium's DNS over HTTPS, set through the preferences it
  keeps for the whole browser (`dns_over_https.mode` and `.templates`):
  `automatic` unless the user chooses a server, then `secure` with that
  server alone, so a name is never asked of the network's servers instead.
  Watched working: with Cloudflare chosen, Cloudflare's own check page
  (1.1.1.1/help) says the browser uses DNS over HTTPS; with nothing chosen,
  it says it does not.
  An address that starts with `http:` is tried over HTTPS first, and
  over HTTP when HTTPS fails: Chromium's HTTPS upgrade. Its HTTPS-First
  "balanced" mode, which Chromium 158 turns on by itself, is turned off: it
  would show Chrome's warning page where HTTPS fails, which pages here
  cannot show, and every site without HTTPS, and the sign-in pages of
  hotel and airport networks, would end as refused. Watched working:
  info.cern.ch, http.badssl.com and neverssl.com load over HTTP;
  example.com, asked for over HTTP, loads over HTTPS.
  "Always use secure connections" is the engine's own, not Chromium's
  HTTPS-only mode, whose warning page could not be shown either: Chromium
  asks for a page over HTTP only once HTTPS failed, so the engine refuses
  a page asked for over HTTP from a site of the internet the user did not
  go on to (`privacy::is_kept_from`), and tells it apart as its own
  failure. Watched working: info.cern.ch refused, then loaded once the user
  went on; example.org loaded over HTTPS; localhost left alone.
  Preferences:
  nothing typed in forms kept to be offered again, nor addresses or cards
  (the browser offers its own addresses and cards),
  and Chromium's own password manager off (`credentials_enable_service`,
  `credentials_enable_autosignin` and its leak check): it never saves,
  fills or signs in, and its `Login Data` file stays empty, the logins
  being Navi's own or the user's password manager's; third-party cookies refused, WebRTC limited to the route the page itself
  takes, no prediction (no DNS lookup, connection, fetch or rendering ahead
  of the user), and sites that declare one owner kept apart. Chromium's own
  traffic was already off: sync, updates of its parts, the pings of links,
  the measurements it sends its maker. Chromium installs no extension the
  user did not add, not even one another program names for Chrome in the
  system's registry (`disable-default-apps`); its own PDF viewer still
  works. The user adds extensions from the Chrome Web Store, through
  Chrome's own dialog, which names what each may do, or from a folder on
  `chrome://extensions` in its developer mode.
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

Extensions (on Windows) are the user's to add, and can change what is
described here:

- An extension with the `privacy`, `proxy` or `contentSettings`
  permission can set the preferences above, or send the pages through a
  proxy. What an extension sets stands over what the browser sets, in
  Chromium, for as long as the extension is on: the browser cannot set its
  own back, and does not try to. It is not silent: the extensions' list by
  the address says **Overrides privacy** under an extension that set one,
  read from what Chromium keeps of it (`preferences`,
  `incognito_preferences` and `regular_only_preferences` of the
  extension in the profile), and **Can change privacy** under one that has
  the permission; the debug log names the preference Chromium refused to
  set. Removed or turned off, its settings go and the browser's come back
  at the next start. Watched: an extension that set WebRTC to name every
  address was named in the list, the browser's setting was refused while it
  was there and back once it was removed.
- The blocker and the cleaning of addresses are the engine's own, apart
  from the extensions' rules: an extension can refuse more, never let
  through what the blocker refused.
- Private windows and private tabs are in Chrome's off-the-record storage
  of the profile. An extension runs there only if the user allowed it in
  private on `chrome://extensions`, as in Chrome: watched, uBlock Origin
  Lite refused a request of its lists in a page of the profile and not in a
  private one, and Dark Reader changed a private page only once allowed.
  An extension allowed there that does not ask to run apart in private
  (`"incognito": "split"`) keeps one state for both, in the profile, as
  in Chrome: what it learns in a private window it may keep.
- An extension reads and changes the pages its permissions name, which may
  be every page, logins included: that is what Chrome's dialog says when it
  is added.

## Translating pages

A page is translated on the computer, by Mozilla's Bergamot engine running
in a page of the browser's own that is never shown: none of its text, and
nothing about it, its address or its language, is sent anywhere. What goes
on the network, only once the user presses **Translate** for a language
whose model is not kept, is what Firefox downloads for the same thing:

- the listings of Firefox's Remote Settings for the engine and the models
  (`firefox.settings.services.mozilla.com`, collections
  `translations-wasm` and `translations-models-v2`), once a run;
- the engine, once, and the files of the model of that pair of languages
  (`firefox-settings-attachments.cdn.mozilla.net`).

They are the browser's own requests, with no cookie, through the engine's
network stack and the system's proxy; Mozilla learns that someone at that
address downloaded a model from that language, as it does of Firefox's
users. Each file is checked against the SHA-256 the listing gives before it
is kept, in `<profile>/translations`; after that, translating from that
language needs no network. The translator's page loads its files from an
origin no server answers (`https://translations.navi.invalid`), answered
by the browser for that page alone; another page asking for it gets
nothing. A private tab translates as any tab does, and keeps none of the
choices of its panel. Telling a page's language reads its `lang` and a
few thousand characters of its text, in the page, and decides in the
browser: nothing is sent for it either.

## Live folders

A live folder fetches the feed it was made from, and nothing else of the
site but its icon. When a folder is made, the address typed is fetched;
if it is a page, the feeds its head names are fetched in turn, three at
most, until one is a feed. After that, the feed alone: a few seconds after
a window opens if it is due, then every 15 min, 30 min, 1 h or 6 h as the
folder says, and when the user asks for a refresh. The feeds are fetched
one after another, a second apart. Each request is a GET sent once, with
no cookie and no stored credential, none kept from the answer, through
the engine's network stack and the system's proxy; it carries an `Accept`
naming feed types and, from the second fetch, the `If-None-Match` and
`If-Modified-Since` the server gave, so a feed that did not change is not
sent again. Redirects are followed five times at most, to HTTP or HTTPS
addresses only, and an answer is read up to 4 MiB. The icon of the feed's
site is the one its pages gave, or else its `/favicon.ico`, fetched once a
run the same way, asking for an image, and kept in memory only. The site
learns that someone at that address reads its feed, as from any feed
reader. The folders, their feeds, the posts listed and which were read are
kept in the profile's `session.json`, with the space; a private window has
no live folder and fetches nothing for one.

## Passwords found in breaches

The passwords kept on this device, and only those, are looked for in the
breaches [Have I Been Pwned](https://haveibeenpwned.com/Passwords) knows,
through its range API. 1Password and Bitwarden check their own.

- **What is sent.** The first 5 of the 40 characters of the password's
  SHA-1, to `https://api.pwnedpasswords.com/range/`, with
  `Add-Padding: true`, which keeps the size of the answer from telling
  which was asked. The service answers with every hash it knows that starts
  so (several hundred), and the comparison is made here. The password, its
  whole hash, the site and the username are never sent. The request is one
  of the browser's own: no cookie, no page's address.
- **When.** As the Passwords page opens, and after an import there. Each
  password is asked about at most once a week. Nothing is asked at other
  times, nor as one signs in.
- **What is kept.** In `passwords.vault`, with the login: whether it was
  found, and when it was asked. A password that changes is asked about
  again.
- **Turning it off.** "Check for breached passwords", under Password health
  on the Passwords page. It is on until turned off. Reused and weak
  passwords are found on the device either way.

"Change password" there asks the site itself, once pressed, for
`/.well-known/change-password`, and for an address that no site has, to
tell those that answer everything with a page. Sites on Apple's list of
such pages are opened at the page listed.

## Notes

The notes are kept in the profile, in `notes.json`, on this computer only:
nothing of them is sent anywhere, and they are the same in every space.
Each is written whole to a file beside it, then put in its place, within
half a second of the last change and when the browser quits; a file that
cannot be read is set aside as `notes.json.damaged` (`.damaged-2` and
on when that name is taken) and the notes start empty; one that cannot even
be moved is never written over. Nothing goes into a note unless the user puts it there: "Add to
notes" and "Add page to notes" keep the text chosen and the page's title
and address, and nothing is taken from pages on its own. A private window
shows the notes as any window does, and a private tab's text or page can
be added to them, as the user asks it; what is added stays once the
private tabs are gone, as a file saved from one does. Clearing browsing
data does not touch the notes, nor does clear on quit; a note goes when
the user deletes it. "Export notes" writes a copy in the downloads folder,
which stays there. The AI tools that drive the browser have no command that
reads or writes the notes.

## What sites store, and where

Every page keeps what sites store (cookies, local storage, IndexedDB, the
cache, service workers) in one of three places, chosen by its tab
(`browser_core::pages::PageStorage`):

- The profile's, in `<profile>/engine/default`: the tabs of every space
  that is not separate.
- A separate space's, in `<profile>/engine/space-<16 hex digits>`: the
  digits are the space's storage, random, saved with the space in
  `session.json`. Each is a Chromium profile of its own, a CEF request
  context made the first time a page of that space opens
  (`engine::storages`). An installed app given **Separate sign-ins** has
  one the same way, saved with the app in `apps.json`; an app without
  them uses the profile's, and is signed in wherever the browser is.
- Private tabs': in memory, gone with the last private tab.

Each place is given the same handlers and the same preferences: the
privacy preferences above, the third-party cookie switch, the languages
spellchecked and the ones sites are told, as each changes
(`privacy::PROFILE_PREFERENCES`, checked by a test). Downloads, the
address cleaner, the blocker, the logins offered and every question a page
asks go through the same code for all of them.

Site permissions (camera, microphone, location, notifications…) are the
browser's own, kept per site in the profile, and are the same in every
space: a site allowed in one is allowed in all, as saved passwords are.
Chromium keeps answers of its own per profile; "forget" in the settings
makes every one of them forget, separate spaces' included, loading those not
in use to do it.

A separate space made to share again, or deleted, has its cookies and cache
deleted at once, and its folder once no page uses it; when the engine still
holds a file of it, the folder goes at the next start, which deletes every
`space-` folder that no saved space or installed app names. An app
uninstalled has its storage deleted the same way. Turned on again, a space
gets a new, empty storage.

## Clearing browsing data

"Clear browsing data" (`Ctrl+Shift+Delete`, `Cmd+Shift+Backspace` on
macOS, the command bar, Settings → Privacy, the history page) clears over a
time range (the last hour, day, week, 4 weeks, or all time) what is ticked.
The browser's own lists are cleared at once; what sites stored is cleared by
the engine (`engine::clearing`), storage by storage, and the dialog stays
up, saying it is clearing, until all of it is done.

Which storages: in a window with separate spaces, "In" chooses every space,
one separate space, or the shared storage (named by the spaces that share
it). Every space means the profile's storage, every separate space's,
those of every window and of the saved session, and every installed app's
with sign-ins of its own, a storage that no page uses being loaded for it. The private pages' storage is never cleared: it is gone
with them. The history, the downloads list and the permissions are the
profile's, the same in every space, and are cleared whatever "In" says.

What each choice deletes, over the range:

- History: the visited pages last visited in the range, whole, with their
  visits and how often they were typed, which is what the address field
  completes from; the archived tabs closed in the range; and the kept icons
  of the sites of those pages and tabs, even a site also visited before the
  range (when its icon was last used would tell when it was visited). All
  time empties all three. The icons already shown in open windows stay
  until the browser quits.
- Cookies and site data: in each storage, the cookies made in the range (by
  their creation date; all of them for all time), and the site data of the
  origins found, of every kind Chromium's `Storage.clearDataForOrigin`
  covers but cookies: local and session storage, IndexedDB, the Cache API,
  service workers, file systems, WebSQL, shared storage, storage buckets,
  interest groups. Site data has no date in Chromium; it is cleared whole
  for the origins visited in the range, as the history says before it is
  cleared, and those of the cookies deleted. For all time, the origins are
  also those of every cookie, of every IndexedDB folder in the storage and
  of the pages open in it, and every kind of data goes. Then the HTTP
  sign-ins given to sites go, and, for all time, the certificate errors the
  user went past. The open connections are closed, so that no site goes on
  with what was cleared.
- Cached images and files: the whole cache of each storage, whatever the
  range: Chromium has no cache by date or by site here.
- Downloads list: the downloads begun in the range that have ended; one
  under way stays. Their files stay. A download kept by a version that did
  not note when it began goes only for all time.
- Site permissions: what was decided in the range about the camera, the
  microphone, the location, notifications and the rest, and the engine's
  own answers for those sites, in every storage. A decision kept by a
  version that did not note when it was made goes only for all time.

The notes are not among the choices: clearing leaves them as they are.

What a ranged clearing leaves, then: the site data of an origin neither
visited in the range nor among the cookies deleted (a site stored something
from inside a frame of another, say, and set no cookie), and the site data
of an origin visited before the range and not since. The site data is
deleted through the developer tools of a hidden page the engine opens in
each storage, on `about:blank`, and closes once every origin is answered
for or after 20 seconds.

"Forget this site" (the command bar, a history row's menu, the site
settings card) asks first, then forgets a site (its host without `www.`,
with its subdomains): its pages in the history and the archive, its kept
icon, its permissions and other site settings, and in every storage,
private pages' included, all its cookies and every kind of its site data
(`http://` and `https://`, with and without `www.`). "Clear site data"
in the site settings card does the same for what the site stored only.

"Clear on quit", in Settings → Privacy, off unless turned on, has the
cookies and site data of every storage, the history, or both cleared for
all time as the browser quits; it waits 15 seconds at most for the engine.
A file in the profile, `clear-at-quit`, says it is still to be done: it is
written when the browser starts with it on, and deleted once it is done.
When the last run ended without doing it, the next start does it, and the
pages of the session wait to load until it is done: a page that loaded
meanwhile was seen to keep its IndexedDB. The hidden pages that clear site
data are closed by the engine itself, so that clearing at quit is not left
waiting on window messages no one dispatches any more.

What is not covered, and what it costs:

- In a build run by hand on Windows (`navi-app`), pages are not sandboxed:
  only a package made by `scripts/package-windows.ps1` is.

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
- A page cannot be cast to a screen or a speaker of the network.
- A page's address typed without `https://` is taken as HTTPS, except for
  this machine and bare IP addresses; a link or a typed `http://` is followed
  as it is, without a warning. Chromium's Safe Browsing is left as CEF has
  it.
- Updates: a few times a day, and first half a minute after it starts, the
  browser fetches the manifest of the latest release from GitHub, where
  Navi is published, and its signature, then the package when it is newer.
  GitHub sees the address the requests come from, as for any download, and
  nothing else is sent: no identifier, no version, no settings. The
  requests are the browser's own, with no cookies, and go through the proxy
  the system is set to. **Settings → General → Updates** turns it off; a
  build made by hand, or one whose installer sets `NAVI_NO_UPDATE`, never
  asks.
- Searching with an image: an image pasted, dropped or pointed at leaves the
  computer only when the user takes a search with it, and goes to the engine
  on the row they took and to no other. Showing it in the command bar sends
  nothing to an engine. The image is sent made smaller and written anew, so
  without what the file says beside the picture: the place, the time, the
  camera. Nor is the name of its file sent: the engine gets `image.jpg` or
  `image.png`. The search is a page load like any other: the engine sees its
  own cookies. Navi keeps no copy of the image. Private windows can search
  with one too; the engine is not told the address the image was found at.
  An image dragged from another program that gives its address only is
  fetched from there when it is dropped, without cookies.
- Passwords: kept on this device, or in the user's password manager. On this
  device they are in one file of the profile, `passwords.vault`, sealed with
  XChaCha20-Poly1305 under a key of 256 random bits the system keeps
  (Credential Manager, keychain), never sent anywhere; so are the keys of
  their one-time codes, whose codes are made on the device, and for 30 days
  at most the strong passwords made for a form that were never saved with a
  login. The rules sites have for passwords are a list that comes with the
  browser: nothing is asked of anyone to make one. An export writes them in
  the clear, to a file the user chose after being told so. A manager,
  1Password or Bitwarden, is reached through its command-line tool, and each
  is asked only for what the user does: listing the logins of the web,
  without passwords; the one password or one-time code filled; a login
  saved. Secrets go to the tool on its input or in its environment, never
  among its arguments, which other programs of the computer can read.
  Bitwarden's session key is kept in memory until the user locks it or
  quits; 1Password's app decides how long its approval lasts. What the tools
  send to their servers is theirs. The text fields of the Passwords page are
  not wiped from memory once read, as the buffers Navi holds passwords in
  are.
- Mods: opening the **Gallery** tab of the Mods page contacts GitHub: it
  searches GitHub's API for repositories with the topic `navi-mod`, then
  fetches each one's `preview.png` from raw.githubusercontent.com. It asks
  only while that tab is opened, and keeps the list for ten minutes.
  Adding a mod from a link fetches it from GitHub, or from the host of the
  `.zip` link; **Check for update** fetches the same link again. Nothing is
  asked on its own, and nothing is sent but the requests themselves: no
  identifier, no version, no list of mods. As for updates, the requests
  carry no cookies and go through the system's proxy.
- Archived tabs: each tab closed, by hand or because it went unseen, is
  written to `archive.json` in the profile with its address, its title,
  the name of its space, when it was closed and why. Only web and file
  addresses are kept, never a private tab's or a private window's. It is
  kept 30 days and 500 tabs at most, the oldest going first; the archive
  page forgets one or all of them, and clearing the history empties it
  too. It stays on the machine. For the archive to close tabs, the session
  keeps when each tab was last seen.
- Site icons: the icon a page reports is kept in `<profile>/icons`, one
  PNG of 64 pixels at most per site, named after the site (its host
  without `www.`), so that pinned tabs, favorites, web panels and the
  new-tab page show it at the next start before any page loads. Only web
  pages' icons are kept, never a private tab's or a private window's. It
  holds 2,000 icons at most, those used least recently going first (a
  file's modification time is when it was last written or shown), which
  tells, like the history, which sites were visited and roughly when.
  Clearing the history deletes them (see above), and so do clear on quit
  and "Forget this site". It stays on the machine.
- Sites are told the languages listed in the system, which tells them a
  little of who reads: the settings can have every site told English
  instead. Either way a page's scripts are told the same as its server.
- AI tools (Claude Code, Claude Desktop, other MCP clients) reach the
  browser only once the user turns them on in the settings, and each only
  once the user allows it. They act with the user's sign-ins on the sites
  they open, and what they read of a page goes to the client, and from it
  to the model's provider. Private tabs and windows, cookies, saved
  passwords, the history as a whole and the settings are out of their
  reach. The browser listens on a pipe (Windows) or a socket (macOS, Linux)
  only the user's account can open, and asks for a secret kept in the
  profile. See [ai-tools.md](ai-tools.md#what-keeps-it-safe).
- Saved addresses and cards stay on the computer, in `autofill.vault` in
  the profile, encrypted under a key of their own the system keeps for the
  user's account; a copy of the profile alone does not open them. A card's
  security code is never kept, nor read from a form. To list them the
  forms' script tells the browser what each field asks for (its kind,
  `autocomplete`, name, id, label and placeholder), never what is in it;
  what the fields hold is told only when the user sends the form, to offer
  to save it, and is dropped when they say no. A page learns an address or
  a card only when the user chooses it in the list, and only the frame
  whose field they went into, at the origin it had then. Private tabs never
  offer to save. A card number is shown in full only after the system
  confirms it is the user (Windows Hello). Mods cannot reach them.
- The chat with Claude sends nothing until the user sends a message. It
  then sends the message, the text of the page in view (unless its chip is
  off) and of the tabs named with `@`, through the user's own Claude Code
  to Anthropic, under the user's Claude account. What Claude reads with its
  tools during the turn goes there too. The panel shows, under each
  message, the tabs that went with it. Private tabs are never offered or
  read, and private windows have no chat. Claude Code is started so that it
  keeps no transcript on disk (`--no-session-persistence`). The browser
  keeps the conversation in memory only, until New chat or the window
  closes. There is no telemetry.
- With an API key instead of Claude Code, the browser sends the same
  things to Anthropic itself (`api.anthropic.com`), under the user's API
  account: each request holds the whole conversation so far, the
  instructions the chat gives Claude and the list of the browser's tools,
  and the answer streams back. It goes through the browser's network stack
  with no cookies. Anthropic keeps API requests as its API terms say, which
  the browser doesn't change. The key is kept by the system, in Windows
  Credential Manager or the macOS keychain, under the user's account and
  apart for each profile; it is never written to the profile's files or to
  the log, and **Remove** in the settings deletes it. A profile for trying
  (`BROWSER_PROFILE`) is the exception for every key: see "A profile for
  trying" below.
- Saved prompts are kept in the profile's settings file, as written.
- The helpers send nothing until their switch is on, each its own, and
  never anything from a private tab or window. They go the way the user
  chose for them, apart from the chat: a coding agent, asked once in an empty folder with none of
  the browser's tools and every tool of its own refused, so its maker gets
  what follows under the user's terms with it; or the API key, with Claude
  Haiku. They send only:
  - **Tidy tab titles**: the titles of tabs with long titles, and each
    one's site (its host), a few at a time. Not the address's path, not the
    page.
  - **Tidy download names**: the file's name, and the title and site of the
    page it came from, once the file is saved and only if its name says
    nothing.
  - **Summarize links**: the peeked page's title, site and readable text
    (at most 12,000 characters), only when **Summarize** is pressed.

  Each request also holds a short fixed instruction, and nothing of the
  user's other tabs, history or cookies. The answers stay in memory; a
  tidied tab name is kept in the session like a name the user gave.

## A profile for trying

A profile named with `BROWSER_PROFILE`, for trying things without touching
the user's own, never asks the system to keep a key. The keys the user's
own profile has the system keep (Windows Credential Manager, the macOS
keychain) are kept in the profile's `keys` folder, in files readable by the
user's account only: the key of the logins on this device, that of the
addresses and cards, and the Claude API key. Chromium keeps a fixed key of
its own for the cookies and site data it seals (its mock keychain on
macOS, its basic store on Linux). On macOS the keychain knows a program by
its signature, and a build made for trying is a new program each time it is
built: it would ask the user for every key, every time. Anyone who can read the profile's folder can read what it
holds, so a profile for trying is for trying, not for anything to keep.
