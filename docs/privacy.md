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
  (the browser offers its own saved logins), third-party cookies refused, WebRTC limited to the route the page itself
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
- Mods: opening the **Gallery** tab of the Mods page contacts GitHub: it
  searches GitHub's API for repositories with the topic `navi-mod`, then
  fetches each one's `preview.png` from raw.githubusercontent.com. It asks
  only while that tab is opened, and keeps the list for ten minutes.
  Adding a mod from a link fetches it from GitHub, or from the host of the
  `.zip` link; **Check for update** fetches the same link again. Nothing is
  asked on its own, and nothing is sent but the requests themselves: no
  identifier, no version, no list of mods. As for updates, the requests
  carry no cookies and go through the system's proxy.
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
